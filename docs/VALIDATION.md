# Validation

gnomon is checked from the outside, by programs that share no code with it. Each one reads the files gnomon writes, writes files for gnomon to read, or runs the same operation on the same input. Where geometry has a closed form, the check uses it.

The reports from the last run are in [docs/validation/](validation/). Running the validators writes fresh copies to `validation/out/`.

## Reference programs

Used for the reports here:

| Program | Version | Used for |
|---|---|---|
| ezdxf | 1.4.5 | DXF audit, entity construction, dimension measurement, ACIS parsing, matplotlib drawing |
| manifold3d | 4.0.0 | booleans, slices and sections of meshes |
| trimesh | 5.2.4 | mesh loading, watertightness, winding, volume, area, inertia |
| Shapely | 2.2.0 | mitred offsets, polygon areas |
| poppler (`pdftoppm`, `pdfinfo`) | 26.01.0 | PDF page size and raster |
| MuPDF (`mutool`) | 1.28.2 | PDF raster, content stream |
| Inkscape | 1.4.4 | SVG raster |

All of these ran under Python 3.14 with NumPy 2.5, Pillow 13 and Matplotlib 3.11, and gnomon was built with Rust 1.96.

## Setup

```sh
python3 -m venv ~/.cache/gnomon-validate/venv
~/.cache/gnomon-validate/venv/bin/pip install ezdxf==1.4.5 manifold3d==4.0.0 trimesh==5.2.4 shapely numpy pillow matplotlib
# and poppler-utils, mupdf-tools (mutool) and inkscape from the system's packages
cargo build --release
G=$PWD/target/release/gnomon          # or wherever CARGO_TARGET_DIR puts it
PY="$HOME/.cache/gnomon-validate/venv/bin/python -I"
```

`-I` keeps the working directory off Python's import path. The validators add their own folder to the path themselves.

## Unit and property tests

```sh
cargo test
```

The 182 tests include the following.

**Curves and regions:**
- Intersections of lines, circles, ellipses, splines and polylines, exact cases and random property tests.
- Offsets, fillets and trims.
- Region booleans with arcs: exact circle cases, and identities on random polygons.
- Hatch clipping: the line length equals area over spacing.
- NURBS: an exact rational circle, derivatives against finite differences, splitting and knot insertion preserving the shape.

**Solids:**
- Every primitive, sweep and boolean passes `validate()`: closed, manifold, oriented, no degenerate faces, positive volume.
- Closed-form polyhedral volumes for n-gon cylinders, frusta, UV spheres, tori (Pappus) and mitred sweeps.
- Inclusion–exclusion, `vol(A∪B) + vol(A∩B) = vol(A) + vol(B)`, to 1e-9 on 1,500 seeded random pairs, many of them coplanar or touching.
- Hidden-line views of boxes, holes and silhouette corners.

**Files:**
- DXF round trips in R12, R2000 and R2007. Geometry survives exactly, and a second generation matches the first to 1e-12 (hatch pattern offsets pass through a rotation and its inverse).
- The same drawing always writes the same bytes.
- STL, OBJ and SAT round trips.

**Commands:**
- Every drawing, editing and 3D command driven through scripts.

## DXF interchange

```sh
$PY validation/validate_dxf.py $G
```

**gnomon writes, ezdxf reads.** gnomon writes its sample drawing, which holds every entity kind, in R12, R2000 and R2007. Then:
- ezdxf audits each file.
- For every entity, ezdxf's own construction is flattened at 1e-4 and compared with gnomon's by symmetric Hausdorff distance. Hatch pattern lines are compared one by one.
- The 3DSOLID's volume is integrated from ezdxf's parse of the ACIS data and compared with the exact volume.

**ezdxf writes, gnomon reads.** ezdxf writes a drawing in R12, R2000, R2004, R2007, R2010, R2013 and R2018, plus binary R2000 and R2018. The drawing holds:
- lines, arcs, circles, ellipses, and fit-point, control-point and rational splines;
- 2D and 3D polylines, polyface and polygon meshes, 3D faces, solids and traces;
- text and multiline text, a block with attributes, an array insert;
- five kinds of dimension, a leader, and five hatches.

gnomon's geometry for each entity is compared with ezdxf's.

**Round trip.** Each ezdxf file is read by gnomon and written again in R12, R2000 and R2007. ezdxf audits the result, and the whole drawing is compared with the original: strokes by Hausdorff distance, filled areas by their symmetric difference.

**Limits:**
- 0.002 drawing units in general.
- 0.01 for LEADER. ezdxf draws a closed filled arrowhead with half-width size·sin 9.46°, and gnomon uses AutoCAD's arrow block, half-width size/6: a 1.4% difference in width.
- In R12 rewrites, 1e-4 of the size of each ellipse and spline, and of each circle or arc in a tilted plane (an ellipse in plan), plus the reference flattening tolerance. R12 stores those curves as polylines.

## Commands

```sh
$PY validation/validate_commands.py $G
```

Each case is a command script run by `gnomon run`. The drawing it saves is read with ezdxf, and the meshes it exports with trimesh. The 98 checks cover:
- FILLET, CHAMFER, TRIM, EXTEND and CIRCLE TTR, against the exact tangency and incidence conditions.
- OFFSET, against Shapely's mitred buffer and closed-form areas.
- HATCH from a picked point, against the analytic area.
- Five dimension types, against ezdxf's `get_measurement()`.
- Arrays and transforms, against matrices.
- Region MASSPROP, against Green's theorem.
- SUBTRACT, UNION and INTERSECT, against manifold3d.
- Solid MASSPROP, against trimesh.
- 3DSOLID, SAT and OBJ export and import.
- SLICE and SECTION, against manifold3d.
- EXTRUDE, REVOLVE and SWEEP, against analytic volumes.
- FLATSHOT views, against an independent ray-cast hidden-line test.

## Plots

```sh
$PY validation/validate_plot.py $G
```

**The sheet.** gnomon plots an A3 sheet at 1:1. Then:
- `pdfinfo` reads the page size.
- `mutool clean -d` exposes the content matrix, which must be 72/25.4 points per millimetre.
- The border edges and a circle are located on a 300 dpi raster.

**The renderers.** poppler and MuPDF rasterise the PDF and Inkscape rasterises the SVG. No renderer's ink may lie more than 2 px from another's.

**The model.** A model-space square plotted at 1:1 must measure 100 mm.

**Against ezdxf.** ezdxf's matplotlib backend draws gnomon's DXF of a text-free drawing. Its ink, scaled to the drawing's extents, must match gnomon's plot.

## Solids

```sh
cargo build --release --example solid_validate
SV=target/release/examples/solid_validate
$SV validation/out/solid                          # gnomon exports
$PY validation/solid_validate.py prepare          # trimesh, manifold3d and ezdxf write inputs
$SV validation/out/solid                          # gnomon imports them
$PY validation/solid_validate.py check            # compare; writes validation/out/solid_report.md
```

The results are in [validation/SOLID_RESULTS.md](../validation/SOLID_RESULTS.md):
- 21 exported solids against trimesh.
- 200 random boolean pairs against manifold3d.
- 84 sections and slices.
- 50 hidden-line views against ray casting.
- SAT files through ezdxf's ACIS parser.
- 45 foreign STL, OBJ and SAT files imported.

ezdxf 1.4.5 cannot load an ACIS lump with more than one shell, as a solid with a void has. `solid_validate.py` patches that one call (`Shell.restore_common`, ezdxf/acis/entities.py line 332).
