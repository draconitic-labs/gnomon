//! gnomon command-line tool.

use gnomon::io::{dxf, plot};
use gnomon::math::*;
use gnomon::model::*;
use gnomon::render;
use std::path::Path;
use std::process::ExitCode;

/// Write to standard output, ending quietly when the reader has gone (`gnomon dump f.dxf | head`).
macro_rules! out {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        if write!(std::io::stdout(), $($t)*).is_err() {
            std::process::exit(0);
        }
    }};
}

macro_rules! outln {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        if writeln!(std::io::stdout(), $($t)*).is_err() {
            std::process::exit(0);
        }
    }};
}

const USAGE: &str = "gnomon — a computer-aided design system

USAGE:
  gnomon convert <in> <out> [--version R12|R2000|R2007] [--layout NAME|--model]
                            [--paper A4|A3|...|WxH] [--scale S]
      Convert between formats by extension: .dxf in; .dxf, .svg, .pdf out.
      PDF and SVG plot model space fitted to the sheet, or a layout at 1:1.
  gnomon info <file.dxf>
      Summarise a drawing: version, layers, blocks, entity counts, extents.
  gnomon sample <out>
      Write a demonstration drawing holding every entity kind (any output format).
  gnomon dump <file.dxf> [--tol T]
      Print flattened model-space geometry, one primitive per line (for validation).
  gnomon check <file.dxf>... [--gap MM] [--unit mm|in|...] [--json] [--fix out.dxf]
      List what would go wrong when a drawing is cut: open contours, doubled lines,
      specks, crossing cuts, text, missing units. Measures cut length and pierces.
      --fix writes a repaired copy, --json prints the results for a program to read. Exits 1 when a problem is found.
  gnomon sheet <file.dxf> <out.pdf|.svg|.dxf> [--paper A4|LETTER|...] [--unit mm|in] [--title T]
      Dimension a flat part and set it on a drawing sheet with a title block.
  gnomon template <file.dxf> <out.pdf> [--paper A4|LETTER|...] [--unit mm|in]
      Plot at full size over as many sheets as it takes, with marks to line them up.
  gnomon run <script.scr> [--open in.dxf] [-o out.dxf|.svg|.pdf]
      Run an AutoCAD-style command script (LINE, CIRCLE, TRIM, HATCH, DIMLINEAR, ...).
      Relative file names in the script resolve against the script's folder.
  gnomon shell [file.dxf]
      Type commands, one complete command per line (\"LINE 0,0 10,0 10,5 C\").
  gnomon help
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(|s| s.as_str()) {
        Some("convert") => convert(&args[1..]),
        Some("info") => info(&args[1..]),
        Some("sample") => sample(&args[1..]),
        Some("dump") => dump(&args[1..]),
        Some("check") => check(&args[1..]),
        Some("sheet") => sheet(&args[1..]),
        Some("template") => template(&args[1..]),
        Some("run") => run(&args[1..]),
        Some("shell") => shell(&args[1..]),
        Some("help") | Some("--help") | Some("-h") | None => {
            out!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command {other:?}\n\n{USAGE}")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gnomon: {e}");
            ExitCode::FAILURE
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn ext(p: &str) -> String {
    Path::new(p).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn load(path: &str) -> Result<Drawing, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    match ext(path).as_str() {
        "dxf" => dxf::read(&bytes).map_err(|e| format!("{path}: {e}")),
        other => Err(format!("{path}: cannot read .{other} files")),
    }
}

fn paper_arg(s: &str) -> Result<Vec2, String> {
    if let Some(p) = paper_size(s) {
        return Ok(p);
    }
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(|| format!("bad paper size {s:?}"))?;
    Ok(v2(w.parse().map_err(|_| format!("bad paper width {w:?}"))?, h.parse().map_err(|_| format!("bad paper height {h:?}"))?))
}

fn convert(args: &[String]) -> Result<(), String> {
    let (input, output) = match args {
        [i, o, ..] if !i.starts_with("--") && !o.starts_with("--") => (i.as_str(), o.as_str()),
        _ => return Err(format!("convert needs an input and an output file\n\n{USAGE}")),
    };
    let d = load(input)?;
    save(&d, input, output, args)
}

fn sample(args: &[String]) -> Result<(), String> {
    let out = args.first().ok_or("sample needs an output file")?;
    save(&gnomon::samples::all_entities(), "sample", out, args)
}

fn dump(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("dump needs a file")?;
    let d = load(path)?;
    let tol = match flag(args, "--tol") {
        Some(t) => t.parse::<f64>().map_err(|_| format!("bad tolerance {t:?}"))?,
        None => 1e-3,
    };
    out!("{}", render::dump(&d, tol));
    Ok(())
}

/// Write a drawing to a file chosen by extension.
fn save(d: &Drawing, input: &str, output: &str, args: &[String]) -> Result<(), String> {
    let d = d.clone();
    let bytes: Vec<u8> = match ext(output).as_str() {
        "dxf" => {
            let v = match flag(args, "--version") {
                Some(s) => dxf::Version::parse(s).ok_or_else(|| format!("unknown DXF version {s:?}"))?,
                None => dxf::Version::R2000,
            };
            dxf::write(&d, v).into_bytes()
        }
        "svg" | "pdf" => {
            let sheets = sheets(&d, args)?;
            if ext(output) == "svg" {
                plot::to_svg(&sheets[0], Some((255, 255, 255))).into_bytes()
            } else {
                plot::to_pdf(&sheets, Path::new(input).file_stem().and_then(|s| s.to_str()).unwrap_or("drawing"))
            }
        }
        other => return Err(format!("cannot write .{other} files")),
    };
    std::fs::write(output, bytes).map_err(|e| format!("{output}: {e}"))
}

fn sheets(d: &Drawing, args: &[String]) -> Result<Vec<render::Sheet>, String> {
    if let Some(name) = flag(args, "--layout") {
        let l = d.layouts.iter().find(|l| l.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("no layout named {name:?}"))?;
        return Ok(vec![render::plot_layout(d, l)]);
    }
    let paper = paper_arg(flag(args, "--paper").unwrap_or("A3"))?;
    let scale = match flag(args, "--scale") {
        Some(s) => Some(s.parse::<f64>().map_err(|_| format!("bad scale {s:?}"))?),
        None => None,
    };
    Ok(vec![render::plot_model(d, paper, 10.0, scale, None)])
}

fn info(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("info needs a file")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let (d, rep) = dxf::read_with_report(&bytes).map_err(|e| format!("{path}: {e}"))?;
    outln!("file:      {path}");
    outln!("version:   {}", if rep.version.is_empty() { "?" } else { &rep.version });
    outln!("layers:    {}", d.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", "));
    let user_blocks: Vec<&str> = d.blocks.iter().filter(|b| !b.anonymous).map(|b| b.name.as_str()).collect();
    let named = if user_blocks.is_empty() { String::new() } else { format!("{} ", user_blocks.join(", ")) };
    outln!("blocks:    {named}({} anonymous)", d.blocks.len() - user_blocks.len());
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for e in &d.entities {
        *counts.entry(e.type_name()).or_default() += 1;
    }
    outln!("entities:  {}", counts.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
    if !rep.skipped.is_empty() {
        outln!("skipped:   {}", rep.skipped.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
    }
    let solids: Vec<f64> = d
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Solid3d(b) => Some(b.volume()),
            _ => None,
        })
        .collect();
    if !solids.is_empty() {
        outln!("solids:    {} (volume {:?})", solids.len(), solids.iter().sum::<f64>());
    }
    for l in &d.layouts {
        outln!("layout:    {} ({}×{} mm, {} viewports, {} entities)", l.name, l.paper.x, l.paper.y, l.viewports.len(), l.entities.len());
    }
    let e = d.extents();
    if !e.is_empty() {
        outln!("extents:   ({:.4}, {:.4}) – ({:.4}, {:.4})", e.min.x, e.min.y, e.max.x, e.max.y);
    }
    Ok(())
}

fn print_log(s: &mut gnomon::cmd::Session) {
    for l in s.log.drain(..) {
        outln!("{l}");
    }
}

fn check(args: &[String]) -> Result<(), String> {
    use gnomon::check::{Check, Level, Options, Repair, repair, unit_mm};
    let valued = ["--gap", "--unit", "--fix"];
    let files: Vec<&String> = args.iter().enumerate().filter(|(i, a)| !a.starts_with("--") && !(*i > 0 && valued.contains(&args[i - 1].as_str()))).map(|(_, a)| a).collect();
    if files.is_empty() {
        return Err("check needs a DXF file".into());
    }
    let gap = flag(args, "--gap").map(|s| s.parse::<f64>().map_err(|_| format!("bad gap {s:?}"))).transpose()?;
    let unit = flag(args, "--unit").map(|s| insunits(s).ok_or(format!("unknown unit {s:?}"))).transpose()?;
    let opts = Options { unit: unit.and_then(unit_mm), gap: gap.unwrap_or(2.0), ..Options::default() };
    let mut bad = 0;
    for f in &files {
        let d = load(f)?;
        let c = Check::new(&d, &opts);
        let inch = matches!(d.header.insunits, 1 | 2 | 3 | 9 | 10) || (c.unit - 25.4).abs() < 1e-9;
        if args.iter().any(|a| a == "--json") {
            outln!("{}", c.json(inch));
            bad += usize::from(!c.ok());
            continue;
        }
        outln!("{f}");
        let (w, h) = if c.bbox.is_empty() { (0.0, 0.0) } else { (c.bbox.width(), c.bbox.height()) };
        outln!("  size    {} x {}", c.show(w, inch), c.show(h, inch));
        outln!("  cut     {}, {} pierces, {} outline(s), {} hole(s)", c.show(c.len, inch), c.pierces, c.parts, c.holes);
        for x in &c.findings {
            let (a, b) = c.say(x, inch);
            outln!("  {} {a}. {b}", ["  note", " check", "PROBLEM"][x.level as usize]);
            for m in x.at.iter().take(5) {
                outln!("            at {:.4}, {:.4}", m.p.x, m.p.y);
            }
        }
        if !c.ok() {
            bad += 1;
        }
        if let Some(out) = flag(args, "--fix") {
            let r = Repair { gaps: opts.gap, unit, ..Repair::default() };
            save(&repair(&d, &c, &opts, &r), f, out, args)?;
            let after = Check::new(&load(out)?, &opts);
            outln!("  wrote {out}: {} left", after.findings.iter().filter(|x| x.level == Level::Problem).count());
        }
    }
    if bad > 0 { Err(format!("{bad} of {} files need a look", files.len())) } else { Ok(()) }
}

/// A checked drawing for sheet work: the drawing, its check, whether to work in inches, the paper.
fn sheet_input(args: &[String]) -> Result<(Drawing, gnomon::check::Check, bool, Vec2, String, String), String> {
    use gnomon::check::{Check, Options, unit_mm};
    let (input, output) = match args {
        [i, o, ..] if !i.starts_with("--") && !o.starts_with("--") => (i, o),
        _ => return Err("an input and an output file are needed".into()),
    };
    let d = load(input)?;
    let unit = flag(args, "--unit").map(|s| insunits(s).ok_or(format!("unknown unit {s:?}"))).transpose()?;
    let opts = Options { unit: if unit_mm(d.header.insunits).is_none() { unit.and_then(unit_mm) } else { None }, ..Options::default() };
    let c = Check::new(&d, &opts);
    let inch = unit.map_or((c.unit - 25.4).abs() < 1e-9, |u| u <= 2);
    let paper = paper_arg(flag(args, "--paper").unwrap_or(if inch { "LETTER" } else { "A4" }))?;
    Ok((d, c, inch, paper, input.clone(), output.clone()))
}

fn write_sheets(sheets: &[render::Sheet], output: &str, title: &str) -> Result<(), String> {
    match ext(output).as_str() {
        "pdf" => std::fs::write(output, plot::to_pdf(sheets, title)),
        "svg" => std::fs::write(output, plot::to_svg(&sheets[0], None)),
        other => return Err(format!("cannot write .{other} here")),
    }
    .map_err(|e| format!("{output}: {e}"))
}

fn sheet(args: &[String]) -> Result<(), String> {
    use gnomon::sheet::{SheetOptions, drawing_sheet, plot_first};
    let (d, c, inch, paper, input, output) = sheet_input(args)?;
    let title = flag(args, "--title").map(str::to_string).unwrap_or_else(|| Path::new(&input).file_stem().and_then(|s| s.to_str()).unwrap_or("Part").to_string());
    let cells = vec![("Cut length".to_string(), c.show(c.len, inch)), ("Pierces".to_string(), c.pierces.to_string())];
    let s = drawing_sheet(&d, &c, &SheetOptions { paper, inch, title: title.clone(), cells, dims: true });
    if ext(&output) == "dxf" {
        return std::fs::write(&output, dxf::write(&s, dxf::Version::R2000)).map_err(|e| format!("{output}: {e}"));
    }
    write_sheets(&[plot_first(&s).unwrap()], &output, &title)
}

fn template(args: &[String]) -> Result<(), String> {
    let (d, c, inch, paper, input, output) = sheet_input(args)?;
    if c.bbox.is_empty() {
        return Err("nothing to plot".into());
    }
    write_sheets(&gnomon::sheet::template(&d, c.unit, c.bbox, paper, inch), &output, &input)
}

/// The INSUNITS code of a unit name.
fn insunits(s: &str) -> Option<i16> {
    Some(match s.to_ascii_lowercase().as_str() {
        "in" | "inch" | "inches" => 1,
        "ft" | "feet" | "foot" => 2,
        "mm" => 4,
        "cm" => 5,
        "m" => 6,
        _ => return None,
    })
}

fn run(args: &[String]) -> Result<(), String> {
    let script = args.first().filter(|a| !a.starts_with('-')).ok_or("run needs a script file")?;
    let text = std::fs::read_to_string(script).map_err(|e| format!("{script}: {e}"))?;
    let dwg = match flag(args, "--open") {
        Some(f) => load(f)?,
        None => Drawing::new(),
    };
    let mut s = gnomon::cmd::Session::new(dwg);
    s.dir = Path::new(script).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    if s.dir.as_os_str().is_empty() {
        s.dir = ".".into();
    }
    let r = s.run_script(&text);
    print_log(&mut s);
    r.map_err(|e| format!("{script}: {e}"))?;
    if let Some(out) = flag(args, "-o") {
        gnomon::cmd::save_drawing(&s, Path::new(out), None, None, None)?;
    }
    Ok(())
}

fn shell(args: &[String]) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let dwg = match args.first() {
        Some(f) => load(f)?,
        None => Drawing::new(),
    };
    let mut s = gnomon::cmd::Session::new(dwg);
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    loop {
        out!("Command: ");
        out.flush().ok();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.eq_ignore_ascii_case("quit") || line.eq_ignore_ascii_case("exit") {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Err(e) = s.execute(line) {
            outln!("{e}");
        }
        print_log(&mut s);
    }
    Ok(())
}
