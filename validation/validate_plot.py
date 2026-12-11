"""Validate gnomon's plots (PDF and SVG) with independent renderers.

- poppler (pdftoppm) and MuPDF (mutool) rasterise gnomon's PDF, Inkscape its SVG; the
  three rasters of the same sheet must carry the same ink.
- A paper-space sheet plotted 1:1 puts its border and a circle at their millimetre
  positions on A3 (measured in the poppler raster at 300 dpi).
- A model-space plot at 1:1 has a 100-unit square measure 100 mm.
- ezdxf's own drawing add-on (matplotlib) renders gnomon's DXF of a text-free drawing;
  its ink, normalised to the drawing's extents, must match gnomon's plot of the same drawing.

    python -I validate_plot.py /path/to/gnomon [out-dir]

Writes out/plot/* and out/plot_report.md; exits 1 on any failure.
"""

import subprocess
import sys
from pathlib import Path

import ezdxf
import matplotlib
import numpy as np
from PIL import Image

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from ezdxf.addons.drawing import Frontend, RenderContext  # noqa: E402
from ezdxf.addons.drawing.config import BackgroundPolicy, ColorPolicy, Configuration  # noqa: E402
from ezdxf.addons.drawing.matplotlib import MatplotlibBackend  # noqa: E402

GNOMON = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2] if len(sys.argv) > 2 else Path(__file__).parent / "out").resolve() / "plot"
OUT.mkdir(parents=True, exist_ok=True)
DPI = 300
PX = DPI / 25.4  # pixels per millimetre
Image.MAX_IMAGE_PIXELS = None

rows = []


def check(case, quantity, got, ref, limit):
    dev = abs(float(got) - float(ref))
    rows.append((case, quantity, float(got), float(ref), dev, limit))


def sh(*args):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise RuntimeError(f"{args[0]} failed: {r.stderr.strip()}")
    return r


def run(name, script):
    scr = OUT / f"{name}.scr"
    scr.write_text(script)
    sh(GNOMON, "run", scr)


def ink(png):
    """Boolean ink mask of a rendered page: pixels clearly off white in any channel (colour
    lines included; renderers convert colour to grey differently)."""
    a = np.asarray(Image.open(png).convert("RGB"), dtype=np.uint8)
    return a.min(axis=2) < 160


def darkness(png):
    """Anti-aliased coverage, 0 (white) .. 1 (black)."""
    return 1.0 - np.asarray(Image.open(png).convert("L"), dtype=np.float64) / 255.0


def poppler(pdf):
    sh("pdftoppm", "-r", DPI, "-png", "-singlefile", pdf, pdf.with_suffix(""))
    return ink(pdf.with_suffix(".png"))


def mupdf(pdf):
    png = pdf.with_name(pdf.stem + "-mupdf.png")
    r = sh("mutool", "draw", "-q", "-r", DPI, "-c", "rgb", "-o", png, pdf)
    return ink(png), r.stderr.strip()


def inkscape(svg):
    png = svg.with_name(svg.stem + "-inkscape.png")
    sh("inkscape", "--export-type=png", f"--export-dpi={DPI}", "--export-area-page", "--export-background=white", "--export-background-opacity=1", f"--export-filename={png}", svg)
    return ink(png)


def dilate(m, k):
    out = m.copy()
    for dy in range(-k, k + 1):
        for dx in range(-k, k + 1):
            if dx * dx + dy * dy > k * k:
                continue
            out |= np.roll(np.roll(m, dy, 0), dx, 1)
    return out


def stray(a, b, k):
    """Fraction of a's ink farther than k pixels from any of b's ink."""
    n = a.sum()
    return float((a & ~dilate(b, k)).sum() / max(n, 1))


def line_centre(profile_idx):
    return float(np.mean(profile_idx)) + 0.5  # pixel i covers [i, i + 1)


def weighted_centre(profile, lo, hi):
    """Coverage-weighted centre of a line crossing pixels lo..hi of a darkness profile."""
    idx = np.arange(lo, hi)
    w = profile[lo:hi]
    return float((w * (idx + 0.5)).sum() / w.sum())


# ---------------------------------------------------------------- paper space: placement

run(
    "sheet",
    "LAYOUT N Sheet A3\nLAYOUT S Sheet\nRECTANG 10,10 410,287\nCIRCLE 210,148.5 50\nLINE 100,40 300,40\n\nPLOT sheet.pdf\nPLOT sheet.svg\n",
)
pdf, svg = OUT / "sheet.pdf", OUT / "sheet.svg"
info = sh("pdfinfo", pdf).stdout
size = [float(x) for x in info.split("Page size:")[1].split("pts")[0].replace("x", " ").split()]
check("sheet PDF", "page width, pt (A3 landscape 1190.55)", size[0], 420 / 25.4 * 72, 0.01)
check("sheet PDF", "page height, pt (841.89)", size[1], 297 / 25.4 * 72, 0.01)
check("sheet PDF", "pages", int(info.split("Pages:")[1].split()[0]), 1, 0)
# The content stream itself (decompressed by MuPDF): its matrix maps millimetres to points.
plain = OUT / "sheet-plain.pdf"
sh("mutool", "clean", "-d", pdf, plain)
cm = next(line for line in plain.read_bytes().decode("latin-1").splitlines() if line.split()[6:7] == ["cm"])
check("sheet PDF", "content matrix, points per millimetre (72 / 25.4)", float(cm.split()[0]), 72 / 25.4, 1e-9)
p = poppler(pdf)
m, warnings = mupdf(pdf)
s = inkscape(svg)
check("sheet PDF", "MuPDF warnings", len(warnings), 0, 0)
check("sheet raster", "poppler and Inkscape page size equal", float(p.shape == s.shape), 1, 0)
H = p.shape[0]
check("sheet raster", "page height, px (297 mm at 300 dpi)", H, round(297 * PX), 1)
# Border: centres of the four sides from the anti-aliased coverage, on bands across the sheet.
dk = darkness(OUT / "sheet.png")
colp = dk[int(H * 0.45) : int(H * 0.55)].sum(0)
rowp = dk[:, int(dk.shape[1] * 0.2) : int(dk.shape[1] * 0.25)].sum(1)


def edge(profile, mm):
    c = int(round(mm * PX))
    return weighted_centre(profile, c - 8, c + 9) / PX


check("sheet border", "left edge x, mm", edge(colp, 10), 10, 0.5 / PX)
check("sheet border", "right edge x, mm", edge(colp, 410), 410, 0.5 / PX)
check("sheet border", "top edge y from the top, mm (297 − 287)", edge(rowp, 10), 10, 0.5 / PX)
check("sheet border", "bottom edge y from the top, mm (297 − 10)", edge(rowp, 287), 287, 0.5 / PX)
# The circle: least-squares fit to its ink pixels.
yy, xx = np.nonzero(p)
cx, cy = 210 * PX, (297 - 148.5) * PX
rr = np.hypot(xx + 0.5 - cx, yy + 0.5 - cy)
sel = np.abs(rr - 50 * PX) < 10
X, Y = xx[sel] + 0.5, yy[sel] + 0.5
A = np.c_[2 * X, 2 * Y, np.ones_like(X)]
sol, *_ = np.linalg.lstsq(A, X * X + Y * Y, rcond=None)
fx, fy = sol[0], sol[1]
fr = np.sqrt(sol[2] + fx * fx + fy * fy)
check("sheet circle", "centre x, mm", fx / PX, 210, 0.5 / PX)
check("sheet circle", "centre y, mm (from the bottom)", 297 - fy / PX, 148.5, 0.5 / PX)
check("sheet circle", "radius, mm", fr / PX, 50, 0.5 / PX)
check("sheet renderers", "poppler ink away from MuPDF ink (> 2 px)", stray(p, m, 2), 0, 1e-3)
check("sheet renderers", "MuPDF ink away from poppler ink (> 2 px)", stray(m, p, 2), 0, 1e-3)
check("sheet renderers", "PDF (poppler) ink away from SVG (Inkscape) ink (> 2 px)", stray(p, s, 2), 0, 1e-3)
check("sheet renderers", "SVG (Inkscape) ink away from PDF (poppler) ink (> 2 px)", stray(s, p, 2), 0, 1e-3)

# ---------------------------------------------------------------- model space: scale

run("scale", "RECTANG 0,0 100,100\nCIRCLE 50,50 30\nPLOT scale.pdf A3 1:1\nPLOT scale.svg A3 1:1\n")
p = poppler(OUT / "scale.pdf")
s = inkscape(OUT / "scale.svg")
band = p[int(p.shape[0] * 0.48) : int(p.shape[0] * 0.52)]
cols = np.nonzero(band.any(0))[0]
prof = darkness(OUT / "scale.png")[int(p.shape[0] * 0.48) : int(p.shape[0] * 0.52)].sum(0)
edges = [weighted_centre(prof, cols.min() - 4, cols.min() + 12), weighted_centre(prof, cols.max() - 11, cols.max() + 5)]
check("model 1:1", "square width on paper, mm", (edges[1] - edges[0]) / PX, 100, 0.5 / PX)
check("model 1:1", "PDF ink away from SVG ink (> 2 px)", stray(p, s, 2), 0, 1e-3)
check("model 1:1", "SVG ink away from PDF ink (> 2 px)", stray(s, p, 2), 0, 1e-3)

# ---------------------------------------------------------------- the bracket example sheet

ex = Path(__file__).resolve().parent.parent / "examples"
bp = OUT / "bracket.pdf"
bp.write_bytes((ex / "bracket.pdf").read_bytes())
p = poppler(bp)
m, warnings = mupdf(bp)
check("bracket sheet", "MuPDF warnings", len(warnings), 0, 0)
check("bracket sheet", "poppler ink away from MuPDF ink (> 2 px)", stray(p, m, 2), 0, 1e-3)
check("bracket sheet", "MuPDF ink away from poppler ink (> 2 px)", stray(m, p, 2), 0, 1e-3)

# ---------------------------------------------------------------- gnomon's plot against ezdxf's rendering

run(
    "shapes",
    "RECTANG F 8 0,0 160,100\nCIRCLE 40,50 20\nARC C 110,50 130,50 90,50\nELLIPSE 110,30 135,30 6\n"
    "SPLINE 10,10 40,30 70,5 100,25 150,10\n\nPLINE 20,80 60,80 A 60,90 L 20,90 C\n"
    "HATCH P ANSI31 1 0 30,85\n\nPOLYGON 6 130,80 I 12\nSAVE R2000 shapes.dxf\nPLOT shapes.pdf A3 Fit\n",
)
doc = ezdxf.readfile(OUT / "shapes.dxf")
fig = plt.figure(figsize=(16.54, 11.69))
ax = fig.add_axes([0, 0, 1, 1])
cfg = Configuration(background_policy=BackgroundPolicy.WHITE, color_policy=ColorPolicy.BLACK, min_lineweight=0.3)
Frontend(RenderContext(doc), MatplotlibBackend(ax), config=cfg).draw_layout(doc.modelspace(), finalize=True)
fig.savefig(OUT / "shapes-ezdxf.png", dpi=DPI)
plt.close(fig)
e = ink(OUT / "shapes-ezdxf.png")
g = poppler(OUT / "shapes.pdf")


def crop(mask):
    ys, xs = np.nonzero(mask)
    return mask[ys.min() : ys.max() + 1, xs.min() : xs.max() + 1]


def normalise(c, size):
    """The cropped ink resized to a common raster (the aspect ratios are checked separately)."""
    return np.asarray(Image.fromarray((c * 255).astype(np.uint8)).resize(size, Image.Resampling.BOX)) > 40


ec, gc = crop(e), crop(g)
eshape, gshape = ec.shape, gc.shape
common = (1600, round(1600 * gshape[0] / gshape[1]))
en, gn = normalise(ec, common), normalise(gc, common)
check("ezdxf vs gnomon", "extents aspect ratio (ezdxf / gnomon)", (eshape[1] / eshape[0]) / (gshape[1] / gshape[0]), 1, 2e-3)
if en.shape == gn.shape:
    check("ezdxf vs gnomon", "gnomon ink away from ezdxf ink (> 3 px of 1600)", stray(gn, en, 3), 0, 5e-3)
    check("ezdxf vs gnomon", "ezdxf ink away from gnomon ink (> 3 px of 1600)", stray(en, gn, 3), 0, 5e-3)
else:
    check("ezdxf vs gnomon", "normalised raster shapes equal", 0, 1, 0)

# ---------------------------------------------------------------- report

fails = [r for r in rows if not r[4] <= r[5]]
lines = ["# gnomon plot validation", "", f"{len(rows)} checks, {len(rows) - len(fails)} passed, {len(fails)} failed.", "",
         "| case | quantity | gnomon | reference | deviation | limit | result |", "|---|---|---|---|---|---|---|"]
for case, q, got, ref, dev, lim in rows:
    lines.append(f"| {case} | {q} | {got:.6g} | {ref:.6g} | {dev:.1e} | {lim:.0e} | {'PASS' if dev <= lim else 'FAIL'} |")
report = OUT.parent / "plot_report.md"
report.write_text("\n".join(lines) + "\n")
for case, q, got, ref, dev, lim in fails:
    print(f"FAIL {case}: {q}: gnomon {got!r} reference {ref!r} (deviation {dev:.2e}, limit {lim:.0e})")
print(f"{len(rows)} checks, {len(fails)} failed; report: {report}")
sys.exit(1 if fails else 0)
