#!/usr/bin/env node
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { basename, dirname, extname, resolve } from "node:path";
import { createInterface } from "node:readline";
import { Gnomon, words } from "./gnomon.mjs";

const VERSION = JSON.parse(readFileSync(new URL("package.json", import.meta.url))).version;
const HELP = `gnomon-dxf ${VERSION}
  gnomon-dxf check <file.dxf>...                       what would stop it being cut
  gnomon-dxf repair <file.dxf> <out.dxf> [--gap MM]    close gaps, take out doubled lines and specks
  gnomon-dxf sheet <file.dxf> <out.pdf|.svg|.dxf>      a dimensioned drawing
  gnomon-dxf template <file.dxf> <out.pdf>             full size over ordinary paper
  gnomon-dxf draw <out.dxf|.pdf> "RECTANG 0,0 100,60" "CIRCLE 50,30 8" ...
  gnomon-dxf mcp                                       serve these to an AI agent over stdio
  Options: --unit mm|in   --paper A4|LETTER|A3|TABLOID   --title TEXT   --material TEXT   --json`;

const stem = f => basename(f, extname(f));
const put = (f, bytes) => { mkdirSync(dirname(resolve(f)), { recursive: true }); writeFileSync(f, bytes); return resolve(f); };
const load = (g, file, unit) => { try { return g.open(readFileSync(file), { unit }); } catch (e) { throw new Error(`${file}: ${e.message}`); } };
// The kind of file asked for by the ending of its name.
function out(g, file, o = {}) {
  const e = extname(file).toLowerCase();
  if (e === ".pdf" || e === ".svg") return put(file, g.sheet(e.slice(1), o));
  if (e === ".dxf") return put(file, o.sheet ? g.sheet("dxf", o) : g.dxf());
  throw new Error(`${file}: the name has to end in .dxf, .pdf or .svg`);
}

// ---- for an agent ----
const S = (properties, required) => ({ type: "object", properties, required, additionalProperties: false });
const str = description => ({ type: "string", description }), unit = { type: "string", enum: ["mm", "in"], description: "Units of the numbers in the file, if it doesn't say or says wrong." };
const TOOLS = [
  { name: "check_dxf", description: "Measure a DXF and find what would stop it being cut: open contours, lines drawn twice, specks, shapes that cross, text that isn't lines, pieces that fall out, missing units. Returns size, cut length, pierces, hole sizes, the findings with their coordinates, and a link that shows the drawing to a person.", inputSchema: S({ path: str("Full path of the DXF file."), unit }, ["path"]), annotations: { readOnlyHint: true } },
  { name: "repair_dxf", description: "Close gaps in outlines, take out doubled lines and specks, turn many-sided circles into true ones, join lines into paths, and write a new DXF. The original is not changed. Returns the check of the new file.", inputSchema: S({ path: str("Full path of the DXF file."), out: str("Full path for the repaired DXF."), gap: { type: "number", description: "Widest gap to close, in millimetres. 2 if left out." }, text_to_lines: { type: "boolean", description: "Also turn text into single-stroke lines." }, width: { type: "number", description: "Scale the drawing to this width in millimetres." }, unit }, ["path", "out"]) },
  { name: "draw_part", description: "Draw a flat part with AutoCAD-style commands, one per line, and write it as a DXF for cutting and a dimensioned PDF. Dimensions are added by themselves. Commands: RECTANG F <corner radius> x1,y1 x2,y2 | CIRCLE x,y D <diameter> | LINE x,y x,y ... C | PLINE x,y x,y ... C (A starts arcs, L goes back to lines) | ARC x,y x,y x,y | POLYGON <sides> x,y I|C <radius> | FILLET R <r> x,y x,y (two points on the edges) | MOVE L  0,0 dx,dy | COPY L  0,0 dx,dy | ROTATE L  x,y <degrees> | MIRROR L  x1,y1 x2,y2 N | ARRAY L  R <rows> <columns> <row gap> <column gap> | ARRAY L  P x,y <count> 360 Y | -LAYER M <name>. L means the last thing drawn and is followed by two spaces. Lines on layers named MARK, ENGRAVE or BEND are not cut. One closed outline, with the holes inside it.", inputSchema: S({ commands: { type: "array", items: { type: "string" }, description: "The commands, in order." }, out: str("Full path for the DXF. A PDF of the same name goes beside it."), unit: { type: "string", enum: ["mm", "in"], description: "Units of the numbers in the commands. mm if left out." }, title: str("Name of the part."), material: str("Material and thickness, for the title block.") }, ["commands", "out"]) },
  { name: "dimension_dxf", description: "Make a dimensioned drawing of a flat part: overall size, hole positions and sizes, slots, corner radii, a scale and a title block. The ending of the name, .pdf, .svg or .dxf, says which kind of file.", inputSchema: S({ path: str("Full path of the DXF file."), out: str("Full path for the drawing."), title: str("Name of the part."), material: str("Material and thickness."), paper: str("A4, A3, LETTER or TABLOID."), unit }, ["path", "out"]) },
  { name: "print_full_size", description: "Make a PDF of a DXF at exactly 1:1, over as many sheets as it takes, with trim lines and a line to check with a ruler.", inputSchema: S({ path: str("Full path of the DXF file."), out: str("Full path for the PDF."), paper: str("A4, A3, LETTER or TABLOID."), unit }, ["path", "out"]) },
];
const see = (g, name, tab) => { const l = g.link(name, tab); return l ? `\nSee it: ${l}` : ""; };
function tool(name, a) {
  const g = new Gnomon();
  switch (name) {
    case "check_dxf": return words(load(g, a.path, a.unit)) + see(g, stem(a.path));
    case "repair_dxf": {
      load(g, a.path, a.unit); g.settings({ unit: a.unit, gap: a.gap ?? 2 });
      g.repair({ gaps: 1, doubles: 1, specks: 1, rounds: 1, join: 1, ...(a.text_to_lines ? { letters: 1 } : {}) });
      if (a.width) g.resize(a.width);
      return `Wrote ${put(a.out, g.dxf())}\n${words(g.report)}${see(g, stem(a.out))}`;
    }
    case "draw_part": {
      g.fresh(a.unit === "in" ? "in" : "mm");
      for (const c of a.commands) try { g.command(c); } catch (e) { throw new Error(`${c}\n${e.message.replace(/^line \d+: /, "")}\nNothing was written.`); }
      const o = { title: a.title || stem(a.out), material: a.material }, pdf = a.out.replace(/\.dxf$/i, "") + ".pdf";
      return `Wrote ${put(a.out, g.dxf())}\nWrote ${out(g, pdf, o)}\n${words(g.report)}${see(g, o.title, "sheet")}`;
    }
    case "dimension_dxf": load(g, a.path, a.unit); return `Wrote ${out(g, a.out, { title: a.title || stem(a.path), material: a.material, paper: a.paper, sheet: true })}${see(g, a.title || stem(a.path), "sheet")}`;
    case "print_full_size": load(g, a.path, a.unit); return `Wrote ${put(a.out, g.template({ title: stem(a.path), paper: a.paper }))}\nPrint it at 100%, with "fit to page" off.`;
    default: throw new Error(`no tool named ${name}`);
  }
}
function serve() {
  const send = m => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\n");
  createInterface({ input: process.stdin }).on("line", line => {
    if (!line.trim()) return;
    let m; try { m = JSON.parse(line); } catch { return send({ id: null, error: { code: -32700, message: "not JSON" } }); }
    if (m.id === undefined) return;
    switch (m.method) {
      case "initialize": return send({ id: m.id, result: { protocolVersion: m.params?.protocolVersion || "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "gnomon", title: "gnomon", version: VERSION, websiteUrl: "https://draconitic.com/gnomon/" } } });
      case "ping": return send({ id: m.id, result: {} });
      case "tools/list": return send({ id: m.id, result: { tools: TOOLS } });
      case "tools/call":
        try { return send({ id: m.id, result: { content: [{ type: "text", text: tool(m.params.name, m.params.arguments || {}) }] } }); }
        catch (e) { return send({ id: m.id, result: { isError: true, content: [{ type: "text", text: e.message }] } }); }
      default: return send({ id: m.id, error: { code: -32601, message: `no method ${m.method}` } });
    }
  });
}

// ---- for a person ----
const argv = process.argv.slice(2), opt = {}, files = [];
for (let i = 0; i < argv.length; i++) if (argv[i] === "--json") opt.json = true; else if (argv[i].startsWith("--")) opt[argv[i].slice(2)] = argv[++i]; else files.push(argv[i]);
const verb = files.shift();
try {
  if (verb === "mcp" || !verb && !process.stdin.isTTY && !argv.length) serve();
  else if (verb === "check" && files.length) {
    let bad = 0;
    for (const f of files) try {
      const g = new Gnomon(), r = load(g, f, opt.unit);
      console.log(opt.json ? JSON.stringify({ file: f, ...r.check }) : `${f}\n  ${words(r).replace(/\n/g, "\n  ")}`);
      if (r.check.findings.some(x => x.level === "problem")) bad++;
    } catch (e) { bad++; console.error(e.message); }
    process.exitCode = bad ? 1 : 0;
  } else if (verb === "repair" && files.length === 2) console.log(tool("repair_dxf", { path: files[0], out: files[1], gap: opt.gap && +opt.gap, unit: opt.unit }));
  else if (verb === "sheet" && files.length === 2) console.log(tool("dimension_dxf", { path: files[0], out: files[1], ...opt }));
  else if (verb === "template" && files.length === 2) console.log(tool("print_full_size", { path: files[0], out: files[1], ...opt }));
  else if (verb === "draw" && files.length > 1) {
    const g = new Gnomon(); g.fresh(opt.unit); files.slice(1).forEach(c => g.command(c));
    console.log(`Wrote ${out(g, files[0], { title: opt.title || stem(files[0]), ...opt })}\n${words(g.report)}${see(g, stem(files[0]))}`);
  } else { console.log(HELP); process.exitCode = verb && verb !== "help" ? 2 : 0; }
} catch (e) { console.error(e.message); process.exitCode = 1; }
