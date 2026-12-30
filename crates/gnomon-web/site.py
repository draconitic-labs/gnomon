#!/usr/bin/env python3
"""Build the web pages: site.py SHELL.html OUT_DIR SAMPLES_DIR

SHELL.html is any page of the site they belong to; its header, footer and stylesheet are used.
Also writes OUT_DIR/embed/ (the tool alone, for framing) and OUT_DIR/gnomon.html (one file, works offline)."""
import base64, hashlib, html, json, pathlib, re, shutil, subprocess, sys

here = pathlib.Path(__file__).parent
page = here / "page"
shell, out, samples = pathlib.Path(sys.argv[1]).read_text(), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
SITE = "https://draconitic.com/gnomon/"

part = lambda name: re.search(rf"<!-- partial:{name}:start -->.*?<!-- partial:{name}:end -->", shell, re.S).group(0)
header, footer = part("header").replace(' aria-current="page"', ""), part("footer")
styles = re.search(r'<link rel="stylesheet" href="(/styles[^"]+)">', shell).group(1)
scripts = "\n".join("  " + m for m in re.findall(r'<script[^>]*src="(?!/product-finder)[^"]+"[^>]*></script[^>]*>', shell))
tool = (page / "tool.html").read_text()
v = hashlib.sha256(b"".join((page / f).read_bytes() for f in ("app.js", "worker.js", "gnomon.css", "gnomon.wasm"))).hexdigest()[:10]

GIT = "https://github.com/draconitic-labs/gnomon"
PAGES = {
    "": dict(
        lead="Drop a file anywhere on the page. It stays on your computer.",
        title="DXF checker and repair", sample="motor-plate", tab="check",
        h1="Open a DXF, see what’s wrong, put it right",
        desc="Find open outlines, lines drawn twice, specks and text that won’t cut in a DXF, and repair them. Measure the cut, put dimensions on it, print it full size.",
        body=f"""<p>gnomon finds the things that stop a part being cut: outlines that don’t close, lines drawn twice, specks, text that is only typing, circles made of straight lines. Repair puts them right. It also measures the cut, puts the dimensions on a drawing sheet, and prints a part full size across ordinary paper.</p>
<h2>What’s wrong with yours</h2>
<!-- links -->
<h2>In a terminal</h2>
<pre><code>cargo install --git {GIT} gnomon
gnomon check part.dxf --fix part-repaired.dxf
gnomon sheet part.dxf part.pdf
gnomon template part.dxf full-size.pdf --paper letter</code></pre>
<p><a href="{GIT}/releases/latest">Download it</a> for Linux, macOS or Windows, or build it with the first line. gnomon is written in Rust with no other libraries, and <a href="{GIT}">the source is on GitHub</a>. For Claude and other MCP clients there’s <a href="{GIT}/blob/main/crates/gnomon-web/npm/README.md">a package</a> that checks, repairs and draws parts. <a href="/gnomon/gnomon.html" download="gnomon.html">This page as one file</a> works with no internet.</p>
<h2>On your own site</h2>
<p>Put your rates in the Cost tab and press “Copy code for a website”. Your customers drop in a DXF, see what’s wrong with it, repair it, and see your price.</p>"""),
    "open-contours": dict(
        lead="Open your file, look at each gap, press Repair and save.",
        title="DXF has open contours: find and close the gaps", link="It says there are open contours",
        sample="open-contours", tab="check", h1="Close the open contours in a DXF",
        desc="Drop the DXF on the page to see where each outline is open and how wide the gap is, then close them and save the file.",
        body="""<p>A contour is open when the last line doesn’t end exactly where the first one starts. A gap of a hundredth of a millimetre is enough, and you can’t see it at any normal zoom. The cutting program then can’t tell the inside from the outside, so it won’t offset for the kerf, fill the shape or quote it.</p>
<ol><li>Open your DXF above. Gaps are circled in red. Click a gap in the list to go to it.</li><li>Set the largest gap to close. 2 mm is a safe start for most parts. Leave slits and engraved lines open.</li><li>Press Repair, look at the part, and save.</li></ol>
<h2>In the program you drew it in</h2>
<ul><li>AutoCAD: <code>PEDIT</code>, <code>Multiple</code>, select everything, <code>Join</code>, and give a fuzz distance a little larger than the gap. <a href="https://help.autodesk.com/view/ACD/2027/ENU?guid=GUID-648BDC21-E835-478F-A318-9D201479998D">Autodesk’s page</a>.</li><li>LightBurn: Edit, Auto-join selected shapes (Alt+J) joins ends within 0.05 mm. For wider gaps use Edit, Close selected paths with tolerance. <a href="https://docs.lightburnsoftware.com/2.2/Reference/CloseSelectedPathsWithTolerance">LightBurn’s page</a>.</li></ul>"""),
    "duplicate-lines": dict(
        lead="Open your file, press Repair and save.",
        title="Remove duplicate and overlapping lines from a DXF", link="It cuts the same line twice",
        sample="lines-drawn-twice", tab="check", h1="Remove duplicate lines from a DXF",
        desc="Find lines that are drawn twice or lie on top of each other in a DXF, take them out, and see how much shorter the cut gets.",
        body="""<p>Two copies of a line look like one. The machine cuts both, which burns the edge, takes longer and costs more. They usually come from exporting a view of a solid, where the front and back edges land on each other, or from copying a shape onto itself.</p>
<p>Open your DXF above. Doubled lines are drawn thick and red, and the list says how much extra cutting they are. Repair keeps one of each, including where a long line covers only part of another.</p>
<h2>In the program you drew it in</h2>
<ul><li>AutoCAD: <code>OVERKILL</code>. It also joins lines that partly overlap. <a href="https://help.autodesk.com/cloudhelp/2027/ENU/AutoCAD-Core/files/GUID-0916FE53-F816-4C40-AA5E-5E8CBFD7F73F.htm">Autodesk’s page</a>.</li><li>LightBurn: ungroup, then Edit, Delete duplicates (Alt+D). It finds shapes that are exactly alike, so a line lying along part of another stays. <a href="https://docs.lightburnsoftware.com/2.2/Reference/DeleteDuplicates">LightBurn’s page</a>.</li></ul>"""),
    "wrong-size": dict(
        lead="Open your file, choose its units or type its width, and save.",
        title="DXF opens at the wrong size: 25.4 times too big or small", link="It opens tiny, or enormous",
        sample="no-units", tab="check", h1="Fix a DXF that opens at the wrong size",
        desc="A DXF can leave out its units, and the next program guesses. Set the right unit or the right width, and save a file that says what it is.",
        body="""<p>A DXF holds plain numbers. If it doesn’t also say “inches” or “millimetres”, the next program guesses. When the guess is wrong the part comes out 25.4 times too big or too small.</p>
<ol><li>Open your DXF above and read the size at the top.</li><li>If it’s wrong, open “The size is wrong” and choose what the numbers are. Or type how wide the part should be and press Scale.</li><li>Save. The new file states its units.</li></ol>
<p>DXF R12 has no place to put the unit at all. Use DXF 2000 or later when you can, and when a machine needs R12, tell the shop which unit it is.</p>
<p>In LightBurn, the unit for files that don’t say is in Settings, under DXF import. <a href="https://docs.lightburnsoftware.com/2.2/Reference/SettingsPreferences">LightBurn’s page</a>.</p>"""),
    "wont-open": dict(
        lead="Drop the file on the page. It stays on your computer.",
        title="DXF won’t open: find out why", link="It won’t open",
        sample="motor-plate", tab="check", h1="Find out why a DXF won’t open",
        desc="Drop the file on the page. If it’s a DWG, a web page or something else with a .dxf name it says so, and it reads past damaged lines.",
        body="""<p>Drop the file on the page above. gnomon reads text and binary DXF from R12 on, reads past damaged lines where it can, and says which lines they were. When it can’t open a file it says what the file is.</p>
<ul><li><strong>It’s a DWG.</strong> Renaming a DWG to .dxf doesn’t change it. Open it in a CAD program and use Save As, DXF.</li><li><strong>It’s a web page.</strong> The download link gave you the site’s page instead of the drawing. On GitHub, use the Raw or Download button.</li><li><strong>It’s empty, or a few lines of text about “git-lfs”.</strong> The download didn’t fetch the real file.</li><li><strong>It opens blank.</strong> The part is on a paper sheet or on a layer that’s switched off, and many cutting programs look at neither. The list says which.</li><li><strong>It opens here and nowhere else.</strong> Save it from here as DXF 2000, or as R12 for an old machine, and try that one.</li></ul>"""),
    "text-to-lines": dict(
        lead="Open your file, press Repair and save.",
        title="Text missing from a DXF when it’s cut or engraved", link="The text disappears",
        sample="text-not-lines", tab="check", h1="Turn the text in a DXF into lines",
        desc="Text in a DXF is stored as typing, and cutting programs skip it. Turn it into lines a machine can follow.",
        body="""<p>Text in a DXF is stored as words and a font name. A cutting program either skips it or swaps the font. To engrave it, the letters have to be lines.</p>
<p>Open your DXF above, leave “Turn the text into lines” ticked, press Repair and save. The letters become single strokes, which suit a pen, a scribe or a laser score. They aren’t closed outlines, so for letters cut out of the sheet, convert the text to outlines in the program where you have the font.</p>
<h2>In the program you drew it in</h2>
<ul><li>AutoCAD: <code>TXTEXP</code>, one of the Express Tools. <a href="https://help.autodesk.com/cloudhelp/2027/ENU/AutoCAD-Core/files/GUID-80BE94B9-2ECE-438E-AEF8-984F7D27E0F9.htm">Autodesk’s page</a>.</li><li>Inkscape: select the text and press Ctrl+Shift+C. <a href="https://inkscape.org/doc/keys.html">Inkscape’s page</a>.</li></ul>"""),
    "round-circles": dict(
        lead="Open your file, press Repair and save.",
        title="Circles in a DXF turned into short straight lines", link="Circles come out as many short lines",
        sample="circles-of-lines", tab="check", h1="Make the circles in a DXF round again",
        desc="Some programs save circles as dozens of straight lines. Turn them back into true circles and arcs a machine cuts smoothly.",
        body="""<p>Some programs write every curve as short straight lines. A machine follows them exactly, so holes come out with flats, and the cutter slows at every corner.</p>
<p>Open your DXF above. Circles made of lines are listed with the places they’re in. Repair puts a true circle in place of each. “Turn free curves into arcs” does the same for splines and ellipses, for machines that only know lines and arcs, and stays within 0.02 mm of the drawing.</p>"""),
    "dxf-to-pdf": dict(
        lead="Open your file and save the sheet.",
        title="DXF to PDF with dimensions", link="I need a drawing with dimensions",
        sample="motor-plate", tab="sheet", h1="Turn a DXF into a dimensioned PDF",
        desc="Open a DXF and get a drawing sheet with the overall size, hole positions, hole sizes and corner radii already on it. Save it as PDF or DXF.",
        body="""<p>Open a flat part and the sheet is drawn for you: overall size, where every hole is, hole and slot sizes with how many there are, corner radii, a standard scale and a title strip. Positions are measured from the lower left corner.</p>
<p>To add a dimension of your own, press Dimension, click two places or a circle, then click where it should go. It appears on the sheet too. Save the PDF to send with the part, or the DXF to go on working on the sheet in a CAD program.</p>"""),
    "print-full-size": dict(
        lead="Open your file, choose the paper and save the PDF.",
        title="Print a DXF full size on ordinary paper", link="I want to print it full size",
        sample="motor-plate", tab="print", h1="Print a DXF full size",
        desc="Make a PDF of a DXF at exactly 1:1, spread over as many Letter or A4 sheets as it takes, with lines to trim and join by.",
        body="""<p>Open the part, choose your paper and save the PDF. If the part is bigger than the paper it’s spread over several sheets that overlap by 10 mm, each with trim lines and its place in the grid.</p>
<p>Print at 100%, with “fit to page” off. Every sheet has a 100 mm line, or 4 inches if you work in inches. Lay a ruler on it before you cut anything.</p>"""),
}


def links(skip):
    rows = [f'<li><a href="/gnomon/{s}/">{p["link"]}</a></li>' for s, p in PAGES.items() if s and s != skip]
    return '<ul class="gn-links">' + "".join(rows) + "</ul>"


def write(slug, p):
    url = SITE + (slug + "/" if slug else "")
    body = p["body"].replace("<!-- links -->", links(slug)) if not slug else p["body"] + "\n<h2>Something else wrong</h2>\n" + links(slug)
    data = {"@context": "https://schema.org", "@type": "WebApplication", "name": "gnomon", "url": url, "description": p["desc"], "applicationCategory": "DesignApplication", "operatingSystem": "Any, in a web browser", "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"}}
    doc = f"""<!DOCTYPE html>
<html lang="en" data-site="draconitic">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{p["title"]} | gnomon</title>
  <meta name="description" content="{html.escape(p["desc"])}">
  <link rel="canonical" href="{url}">
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="Draconitic">
  <meta property="og:title" content="{p["title"]}">
  <meta property="og:description" content="{html.escape(p["desc"])}">
  <meta property="og:url" content="{url}">
  <meta property="og:image" content="{SITE}card.png?v={v}">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="theme-color" content="#111315">
  <link rel="icon" href="/favicon.ico" sizes="any">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="apple-touch-icon" href="/apple-touch-icon.png">
  <link rel="preload" href="/fonts/public-sans-wght-normal.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="{styles}">
  <link rel="stylesheet" href="/gnomon/gnomon.css?v={v}">
{scripts}
  <script src="/gnomon/app.js?v={v}" defer></script>
  <script type="application/ld+json">{json.dumps(data, ensure_ascii=False)}</script>
</head>
<body>
{header}
<main id="main" class="program">
<header class="gn-top"><h1>{p["h1"]}</h1><p>{p["lead"]}</p></header>
{tool.replace('id="gn-tool"', f'id="gn-tool" data-sample="{p["sample"]}" data-tab="{p["tab"]}"', 1)}
<div class="gn-about">
{body}
</div>
<div class="gn-next" data-next-door="gnomon"></div><script src="/next-door.js" defer></script>
</main>
{footer}
</body>
</html>
"""
    f = out / slug / "index.html"
    f.parent.mkdir(parents=True, exist_ok=True)
    f.write_text(doc)


for slug, p in PAGES.items():
    write(slug, p)
for f in ("app.js", "worker.js", "gnomon.css", "gnomon.wasm"):
    shutil.copy(page / f, out / f)
(out / "gnomon.wasm").chmod(0o644)
(out / "samples").mkdir(exist_ok=True)
for f in samples.glob("*.dxf"):
    shutil.copy(f, out / "samples" / f.name)

(out / "embed").mkdir(exist_ok=True)
(out / "embed" / "index.html").write_text(f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>gnomon</title>
  <meta name="robots" content="noindex">
  <link rel="canonical" href="{SITE}">
  <link rel="icon" href="/favicon.svg" type="image/svg+xml">
  <link rel="stylesheet" href="/tokens.css">
  <link rel="stylesheet" href="/gnomon/gnomon.css?v={v}">
  <script src="/gnomon/app.js?v={v}" defer></script>
</head>
<body class="gn-embed">
{tool}
</body>
</html>
""")

# One file: the program, its worker and a sample inside the page.
b64 = lambda f: base64.b64encode(pathlib.Path(f).read_bytes()).decode()
app = (page / "app.js").read_text()
one = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>gnomon</title>
<link rel="icon" href="data:,">
<style>
{(page / "gnomon.css").read_text()}
</style>
</head>
<body class="gn-embed">
{tool}
<script>
{{
  const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));
  window.GNOMON = {{ worker: URL.createObjectURL(new Blob([{json.dumps((page / "worker.js").read_text())}], {{ type: "text/javascript" }})), wasm: bytes("{b64(page / "gnomon.wasm")}").buffer, sample: {{ "motor-plate": bytes("{b64(samples / "motor-plate.dxf")}") }} }};
}}
</script>
<script>
{app.replace('const base = new URL(".", document.currentScript.src);', 'const base = new URL("https://draconitic.com/gnomon/");')}
</script>
</body>
</html>
"""
(out / "gnomon.html").write_text(one)
for f in ("gnomon.wasm", "app.js", "gnomon.css", "worker.js"):
    subprocess.run(["brotli", "-f", "-q", "11", str(out / f), "-o", str(out / (f + ".br"))], check=True)
print("built", out, v)
