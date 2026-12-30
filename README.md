# gnomon

[![CI](https://github.com/draconitic-labs/gnomon/actions/workflows/ci.yml/badge.svg)](https://github.com/draconitic-labs/gnomon/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Draft a part, turn its outline into a solid and plot a dimensioned sheet. gnomon is a CAD program and a Rust library. Its single crate handles the geometry, drawing database, file formats and rendering without external dependencies.

It also finds what would stop a DXF being cut, repairs it, puts dimensions on it and prints it full size.

**[Open a DXF in your browser](https://draconitic.com/gnomon/)**, with nothing to install. The page runs this program on your own computer.

[![A motor plate open in the browser: size, cut length, pierces and holes on the right](docs/images/browser.png)](https://draconitic.com/gnomon/)

In a terminal, use AutoCAD-style commands in a shell or script.

![A bracket drawn by examples/bracket.scr: filleted plate, slots, centre lines, dimensions, a leader and a hatched section, on an A3 sheet with a title block](docs/images/bracket-sheet.png)

## Install

[Download the program](https://github.com/draconitic-labs/gnomon/releases/latest) for Linux, macOS or Windows, or build it with Rust 1.85 or later:

```sh
cargo install --git https://github.com/draconitic-labs/gnomon gnomon
```

For Node, and for Claude and other MCP clients, there is [a package](crates/gnomon-web/npm/README.md) with the same checks and drawing tools.

## Check a part before it's cut

```sh
gnomon check part.dxf                          # what would stop it being cut
gnomon check part.dxf --fix part-repaired.dxf  # and a repaired copy
gnomon sheet part.dxf part.pdf                 # a dimensioned drawing
gnomon template part.dxf full-size.pdf         # 1:1 over ordinary paper
```

```
part.dxf
  size    130 mm x 70 mm
  cut     585.82 mm, 5 pierces, 1 outline(s), 4 hole(s)
  PROBLEM 1 gap, 0.08 mm. The outline stops short of closing, so a machine can't tell the part from the scrap.
```

`check` finds gaps, lines drawn twice or lying on others, specks, shapes that cross, text that isn't lines, loose middles, circles made of straight lines, missing units and a sheet edge drawn round the parts. It exits with 1 when a file has a problem. [The test parts](crates/gnomon/tests/parts) come with their right answers, for trying any checker on.

## Draw the bracket

From the repository root, copy the script into an empty directory so its output won't overwrite the checked-in examples.

```sh
mkdir demo
cp examples/bracket.scr demo/
gnomon run demo/bracket.scr
gnomon info demo/bracket.dxf
```

Look beside the script for `bracket.dxf`, the A3 sheet in `bracket.pdf` and a view of the model in `bracket-model.svg`. The `info` report lists layers, blocks, entities, solids, layouts and extents.

## Plot or convert a drawing

Use `--layout Sheet` to plot the bracket's named layout at 1:1. Use `--model --paper A3` to fit model space to an A3 sheet.

```sh
gnomon convert demo/bracket.dxf drawing.pdf --layout Sheet
gnomon convert demo/bracket.dxf drawing.svg --model --paper A3
gnomon convert demo/bracket.dxf old.dxf --version R12
```

For an existing drawing, `gnomon shell drawing.dxf` takes one complete command per line. To run a script and plot model space in one pass, use `gnomon run part.scr -o part.pdf`.

## Write a script

A space or newline ends an input. A blank line means Enter. Here the blank line finishes the hatch before the dimension command starts.

```
; a plate with rounded corners, a hole, a hatch and a dimension
RECTANG F 5 0,0 80,50
CIRCLE 40,25 12
HATCH P ANSI31 1 0 10,10

DIMLINEAR 0,0 80,0 40,-10
SAVE R2000 plate.dxf
PLOT plate.pdf A4 Fit
```

## Model a solid

[The pillow block script](examples/pillow_block.scr) extrudes a rounded base, adds a cylinder and cuts three holes. `MASSPROP` measures the result. `FLATSHOT` draws the visible and hidden edges from a chosen direction.

![Front, top, right and isometric hidden-line views of a pillow block, modelled as a solid by examples/pillow_block.scr and drawn with FLATSHOT](docs/images/pillow-block-views.png)

```
RECTANG F 5 0,0 80,40
EXTRUDE L

10
CYLINDER 40,20,0 14 30
UNION ALL

CYLINDER 12,20,-1 4 12
CYLINDER 68,20,-1 4 12
CYLINDER 40,20,-1 8 32
SUBTRACT 40,0

16,20 72,20 48,20

LUPREC 4
MASSPROP 40,0

FLATSHOT SEiso 280,0
```

<details>
<summary>Mass properties of the finished block</summary>

```
Volume: 37036.5383
Surface area: 11833.2091
Bounding box: X: 0.0000 -- 80.0000  Y: 0.0000 -- 40.0000  Z: 0.0000 -- 30.0000
Centroid: X: 40.0000  Y: 20.0000  Z: 8.3502
Moments of inertia: X: 24043910.6061  Y: 80239244.2231  Z: 95196457.5440
Products of inertia: XY: 29629230.6365  YZ: 6185251.8541  ZX: 12370503.7083
Radii of gyration: X: 25.4793  Y: 46.5456  Z: 50.6985
Principal moments about centroid: I: 6646890.0295  J: 18398377.6917  K: 21123380.9527
```

</details>

## Call gnomon from Rust

Run `cargo run --release --example library` from the repository root to write `plate.dxf`, `plate.pdf` and `plate.stl` in the current directory. The [full Rust example](crates/gnomon/examples/library.rs) includes imports and error handling.

```rust
let mut s = Session::new(Drawing::new());
s.run_script("RECTANG F 5 0,0 80,50\nCIRCLE 40,25 12\n")?;
std::fs::write("plate.dxf", dxf::write(&s.dwg, dxf::Version::R2000))?;

let plate = Solid::box_(v3(0.0, 0.0, 0.0), v3(80.0, 50.0, 10.0))?
    .subtract(&Solid::cylinder(v3(40.0, 25.0, -1.0), 12.0, 12.0, 64)?)?;
println!("volume {}", plate.mass_props().volume);
let iso = plate.view(View::IsoSE); // visible and hidden 2D segments
```

## Commands

The drafting tools keep circular arcs intact in region operations. Pick a point to trace a boundary, then fill it with a solid colour or one of 17 hatch patterns. Paper-space layouts support clipped viewports.

For solids, `FACETDEV` controls the chord tolerance when approximating curved surfaces with planar faces. `FLATSHOT` offers ten standard views.

| Group | Commands |
|---|---|
| Draw | LINE, PLINE, CIRCLE, ARC, ELLIPSE, RECTANG, POLYGON, POINT, XLINE, RAY, SPLINE, DONUT, SOLID, HATCH, REGION, BOUNDARY, TEXT, MTEXT, BLOCK, ATTDEF, INSERT, MINSERT |
| Modify | ERASE, OOPS, MOVE, COPY, ROTATE, SCALE, MIRROR, OFFSET, TRIM, EXTEND, FILLET, CHAMFER, BREAK, JOIN, LENGTHEN, EXPLODE, ARRAY, STRETCH, DIVIDE, MEASURE, CHPROP, MATCHPROP, PEDIT |
| Annotate | DIMLINEAR, DIMALIGNED, DIMRADIUS, DIMDIAMETER, DIMANGULAR, DIMORDINATE, DIMBASELINE, DIMCONTINUE, LEADER |
| Properties | LAYER, COLOR, LINETYPE, LWEIGHT, STYLE, DIMSTYLE, UNITS, LIMITS, SETVAR and system variables (LTSCALE, LUPREC, FILLETRAD, FACETDEV, DIM*, ...) |
| Inquiry | DIST, ID, AREA, LIST, MASSPROP |
| 3D | BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS, PYRAMID, EXTRUDE, REVOLVE, SWEEP, UNION, SUBTRACT, INTERSECT, SLICE, SECTION, 3DMOVE, ROTATE3D, MIRROR3D, FLATSHOT, IMPORT, STLOUT |
| Layouts and files | LAYOUT, MODEL, MVIEW, MSPACE, PSPACE, ZOOM, PAN, NEW, OPEN, SAVE, EXPORT, PLOT, PURGE, SCRIPT |

Short names such as `L`, `C`, `TR`, `F`, `DLI` and `EXT` work too. For keywords, type the capital letters, as in `CE` for `CEnter`.

## Files and limits

| Format | Read | Write |
|---|---|---|
| DXF, ASCII and binary | R12 to R2018 | R12, R2000, R2007 |
| PDF | | vector, true scale, compressed |
| SVG | | vector, true scale |
| STL, ASCII and binary | yes | yes |
| Wavefront OBJ | yes | yes |
| ACIS SAT 7.0 | planar faces | yes |

- **DXF R12** lacks ellipses, splines, hatches and 3D solids. gnomon flattens ellipses and splines to polylines within 1e-4 of their size. The same applies to tilted circles and arcs. Hatches become lines or SOLID fills, and solids become polyface meshes.
- **DXF solids** use enciphered SAT in `3DSOLID` entities. R2013 and later use binary SAB. gnomon skips those solids and lists them in the read report alongside unsupported entities such as MLINE, IMAGE, TABLE and MULTILEADER.
- **SAT** import accepts planar faces only. Curved ACIS geometry is rejected.
- **Text** uses gnomon's own stroke font. TrueType and DWG are unsupported.

## Validation

CI runs 193 unit and property tests on Linux, Windows and macOS. For 1,500 seeded pairs of solids, the Boolean operations satisfy inclusion–exclusion to 1e-9. [Validation reports and commands](docs/VALIDATION.md) show how to repeat the comparisons.

<details>
<summary>Geometry, file compatibility and rendering measurements</summary>

| Check | Reference | Result |
| --- | --- | --- |
| DXF that gnomon writes, R12, R2000, R2007 | ezdxf 1.4.5 `audit()` | 0 errors, 0 fixes |
| Geometry of every entity in those files | ezdxf's own construction of each entity | 1.0e-4, the flattening tolerance, leader arrowheads 5.7e-3, because ezdxf draws them narrower |
| DXF that ezdxf writes, R12 to R2018, ASCII and binary | read by gnomon, against ezdxf's construction | 1.4e-4, leader arrowheads 4.0e-4 |
| ezdxf files read and rewritten by gnomon in each version | ezdxf `audit()` and geometry against the original | 0 audit errors, 1.4e-4, and in R12 within the polyline tolerance of each curve (4.4e-3 on a 45-unit spline) |
| Solid stored as 3DSOLID in DXF | volume from ezdxf's ACIS parser, against the exact volume | 1.8e-16 relative, R12 polyface 1.7e-14 |
| FILLET, CHAMFER, TRIM, EXTEND, CIRCLE TTR, ARRAY, transforms | closed-form tangency, distance and position | within 7.1e-15, most exact |
| OFFSET of a slot outline, outside and inside | Shapely's mitred buffer, closed-form area | 1.5e-7, the size of the arc flattening on both sides, area 1.6e-9 relative |
| Dimensions | ezdxf `get_measurement()` | equal within 4e-15 |
| Hatch from a picked point, region mass properties | Closed form and Green's theorem | 2.3e-9 relative, 3e-11 relative |
| Solid booleans, 200 random pairs × 3 operations | manifold3d on the same triangles | 1.7e-15 of the volumes |
| Volume, area, centroid and inertia of 21 solids | trimesh | within 1.5e-14 relative |
| Sections and slices, 84 cuts | manifold3d `slice` and `split_by_plane` | areas 1.3e-15 of the diagonal², volumes 4.2e-15 relative |
| Hidden-line views, 53 views | ray casting of every edge, sampled along its length | 0 disagreements in 44,672 samples |
| SAT files | Topology counts and volume from ezdxf's ACIS parser | all equal, 1.5e-14 relative |
| STL and OBJ, both directions | trimesh and manifold3d | watertight, consistently wound, 5.1e-15 relative |
| PDF sheets at 1:1 | page size, content matrix, and lines measured on 300 dpi rasters | page size to 0.01 pt, 72/25.4 pt per mm, edges within 0.033 mm |
| PDF and SVG output | poppler, MuPDF and Inkscape | no ink more than 2 px from another renderer's |
| A drawing plotted by gnomon and by ezdxf's matplotlib backend | raster comparison | no ink more than 3 px of 1600 from the other's |

The validator patches one call in ezdxf 1.4.5 (`Shell.restore_common`, `entities.py` line 332). That version cannot load an ACIS lump with several shells, such as a solid with a void.

</details>

## License

[MIT](LICENSE)
