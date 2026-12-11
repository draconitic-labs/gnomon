# gnomon

[![CI](https://github.com/draconitic-labs/gnomon/actions/workflows/ci.yml/badge.svg)](https://github.com/draconitic-labs/gnomon/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

A computer-aided design system in pure Rust with no dependencies. It covers 2D drafting, editing, dimensions, hatching, blocks, paper-space layouts and plotting, 3D solid modelling with hidden-line views, and DXF, SVG, PDF, STL, OBJ and ACIS SAT files.

You drive it with AutoCAD-style commands, typed in a shell or run from a script, or call it from Rust as a library. Every part of it is in one crate: the geometry kernel, the drawing database, the solid modeller, the file formats, the renderer and the PDF writer, deflate compression included.

![A bracket drawn by examples/bracket.scr: filleted plate, slots, centre lines, dimensions, a leader and a hatched section, on an A3 sheet with a title block](docs/images/bracket-sheet.png)

![Front, top, right and isometric hidden-line views of a pillow block, modelled as a solid by examples/pillow_block.scr and drawn with FLATSHOT](docs/images/pillow-block-views.png)

A gnomon is the part of a sundial that casts the shadow. To Greek geometers it was also the carpenter's square.

## What it does

**2D drafting:**
- **Drawing:** lines, polylines with arcs and widths, circles (centre, 2P, 3P, TTR), arcs, ellipses, NURBS splines, rectangles with fillets or chamfers, polygons, donuts, points, rays, construction lines, solids, text and multiline text in a drafting stroke font, blocks with attributes, and arrays of inserts.
- **Editing:** MOVE, COPY, ROTATE, SCALE, MIRROR, OFFSET, TRIM, EXTEND, FILLET, CHAMFER, BREAK, JOIN, LENGTHEN, STRETCH, EXPLODE, rectangular and polar ARRAY, DIVIDE, MEASURE, PEDIT, MATCHPROP, ERASE, OOPS.
- **Regions:** booleans that keep arcs as true arcs, boundary detection from a picked point, area and mass properties.
- **Annotation:** linear, aligned, radius, diameter, angular, ordinate, baseline and continued dimensions under dimension styles, leaders, and hatching with 17 patterns (ANSI31 to ANSI38 among them) or solid fill.
- **Properties:** layers, colours (ACI and true colour), linetypes, lineweights, text styles and units.
- **Plotting:** paper-space layouts with clipped viewports, plotted at true scale to PDF and SVG.

**3D solids:**
- **Making solids:** box, wedge, cylinder, cone, sphere, torus and pyramid; EXTRUDE (with taper), REVOLVE and SWEEP from 2D profiles.
- **Combining and cutting:** UNION, SUBTRACT and INTERSECT; SLICE and SECTION; 3DMOVE, ROTATE3D and MIRROR3D.
- **Measuring and viewing:** MASSPROP for volume, centroid, inertia tensor and principal moments; FLATSHOT hidden-line views from any of the ten standard directions.
- **The modeller:** solids are boundary representations with planar faces. Curved shapes are faceted to a chord tolerance, the FACETDEV variable.

**Files:**

| Format | Read | Write |
|---|---|---|
| DXF, ASCII and binary | R12 to R2018 | R12, R2000, R2007 |
| PDF | | vector, true scale, compressed |
| SVG | | vector, true scale |
| STL, ASCII and binary | yes | yes |
| Wavefront OBJ | yes | yes |
| ACIS SAT 7.0 | planar faces | yes |

In DXF, solids travel as 3DSOLID entities carrying enciphered SAT. R12 has no ELLIPSE, SPLINE, HATCH or 3DSOLID. When writing R12, gnomon turns ellipses and splines into polylines within 1e-4 of their size (circles and arcs in tilted planes too, as they are ellipses in plan), hatches into their lines or SOLID fills, and solids into polyface meshes.

## How far to trust it

Each check compares gnomon with an independent program reading the same file or running on the same input, or with a closed-form result. Commands to reproduce them are in [docs/VALIDATION.md](docs/VALIDATION.md), with the full reports.

| Check | Reference | Result |
| --- | --- | --- |
| DXF that gnomon writes, R12, R2000, R2007 | ezdxf 1.4.5 `audit()` | 0 errors, 0 fixes |
| Geometry of every entity in those files | ezdxf's own construction of each entity | 1.0e-4, the flattening tolerance; leader arrowheads 5.7e-3, a convention: ezdxf draws them narrower |
| DXF that ezdxf writes, R12 to R2018, ASCII and binary | read by gnomon, against ezdxf's construction | 1.4e-4; leader arrowheads 4.0e-4 |
| ezdxf files read and rewritten by gnomon in each version | ezdxf `audit()` and geometry against the original | 0 audit errors; 1.4e-4, and in R12 within the polyline tolerance of each curve (4.4e-3 on a 45-unit spline) |
| Solid stored as 3DSOLID in DXF | volume from ezdxf's ACIS parser, against the exact volume | 1.8e-16 relative; R12 polyface 1.7e-14 |
| FILLET, CHAMFER, TRIM, EXTEND, CIRCLE TTR, ARRAY, transforms | closed-form tangency, distance and position | within 7.1e-15, most exact |
| OFFSET of a slot outline, outside and inside | Shapely's mitred buffer, closed-form area | 1.5e-7, the size of the arc flattening on both sides; area 1.6e-9 relative |
| Dimensions | ezdxf `get_measurement()` | equal within 4e-15 |
| Hatch from a picked point, region mass properties | closed form; Green's theorem | 2.3e-9 relative; 3e-11 relative |
| Solid booleans, 200 random pairs × 3 operations | manifold3d on the same triangles | 1.7e-15 of the volumes |
| Solid mass properties: volume, area, centroid, inertia tensor, 21 solids | trimesh | within 1.5e-14 relative |
| Sections and slices, 84 cuts | manifold3d `slice` and `split_by_plane` | areas 1.3e-15 of the diagonal², volumes 4.2e-15 relative |
| Hidden-line views, 53 views | ray casting of every edge, sampled along its length | 0 disagreements in 44,672 samples |
| SAT files | ezdxf's ACIS parser: topology counts and volume | all equal; 1.5e-14 relative |
| STL and OBJ, both directions | trimesh and manifold3d | watertight, consistently wound; 5.1e-15 relative |
| PDF sheets at 1:1 | page size, content matrix, and lines measured on 300 dpi rasters | page size to 0.01 pt, 72/25.4 pt per mm, edges within 0.033 mm |
| PDF and SVG output | poppler, MuPDF and Inkscape | no ink more than 2 px from another renderer's |
| A drawing plotted by gnomon and by ezdxf's matplotlib backend | raster comparison | no ink more than 3 px of 1600 from the other's |

182 unit and property tests run in CI on Linux, Windows and macOS. Among them, inclusion–exclusion identities hold to 1e-9 on 1,500 seeded random boolean pairs.

Found along the way: ezdxf 1.4.5 cannot load an ACIS lump with more than one shell, as a solid with a void has. The validator patches that one call (`Shell.restore_common`, entities.py line 332).

## Install

Rust 1.85 or later:

```
cargo install --path crates/gnomon
```

## Use

```
gnomon run examples/bracket.scr                  # run a command script (writes DXF, PDF, SVG as the script says)
gnomon run part.scr -o part.pdf                  # and plot model space to a sheet
gnomon convert drawing.dxf drawing.pdf --layout Sheet      # a layout at 1:1
gnomon convert drawing.dxf drawing.svg --model --paper A3   # model space fitted to a sheet
gnomon convert drawing.dxf old.dxf --version R12
gnomon info examples/pillow_block.dxf            # version, layers, blocks, entity counts, solids, extents
gnomon shell drawing.dxf                         # type commands, one complete command per line
```

A script is what you would type at a command line: a space or a new line ends an input, and a blank line is Enter.

```
; a plate with rounded corners, a hole, a hatch and a dimension
RECTANG F 5 0,0 80,50
CIRCLE 40,25 12
HATCH P ANSI31 1 0 10,10

DIMLINEAR 0,0 80,0 40,-10
SAVE R2000 plate.dxf
PLOT plate.pdf A4 Fit
```

Solids work the same way. From [examples/pillow_block.scr](examples/pillow_block.scr):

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

As a library, see [crates/gnomon/examples/library.rs](crates/gnomon/examples/library.rs):

```rust
let mut s = Session::new(Drawing::new());
s.run_script("RECTANG F 5 0,0 80,50\nCIRCLE 40,25 12\n")?;
std::fs::write("plate.dxf", dxf::write(&s.dwg, dxf::Version::R2000))?;

let plate = Solid::box_(v3(0.0, 0.0, 0.0), v3(80.0, 50.0, 10.0))?
    .subtract(&Solid::cylinder(v3(40.0, 25.0, -1.0), 12.0, 12.0, 64)?)?;
println!("volume {}", plate.mass_props().volume);
let iso = plate.view(View::IsoSE); // visible and hidden 2D segments
```

### Commands

| Group | Commands |
|---|---|
| Draw | LINE, PLINE, CIRCLE, ARC, ELLIPSE, RECTANG, POLYGON, POINT, XLINE, RAY, SPLINE, DONUT, SOLID, HATCH, REGION, BOUNDARY, TEXT, MTEXT, BLOCK, ATTDEF, INSERT, MINSERT |
| Modify | ERASE, OOPS, MOVE, COPY, ROTATE, SCALE, MIRROR, OFFSET, TRIM, EXTEND, FILLET, CHAMFER, BREAK, JOIN, LENGTHEN, EXPLODE, ARRAY, STRETCH, DIVIDE, MEASURE, CHPROP, MATCHPROP, PEDIT |
| Annotate | DIMLINEAR, DIMALIGNED, DIMRADIUS, DIMDIAMETER, DIMANGULAR, DIMORDINATE, DIMBASELINE, DIMCONTINUE, LEADER |
| Properties | LAYER, COLOR, LINETYPE, LWEIGHT, STYLE, DIMSTYLE, UNITS, LIMITS, SETVAR and system variables (LTSCALE, LUPREC, FILLETRAD, FACETDEV, DIM*, ...) |
| Inquiry | DIST, ID, AREA, LIST, MASSPROP |
| 3D | BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS, PYRAMID, EXTRUDE, REVOLVE, SWEEP, UNION, SUBTRACT, INTERSECT, SLICE, SECTION, 3DMOVE, ROTATE3D, MIRROR3D, FLATSHOT, IMPORT, STLOUT |
| Layouts and files | LAYOUT, MODEL, MVIEW, MSPACE, PSPACE, ZOOM, PAN, NEW, OPEN, SAVE, EXPORT, PLOT, PURGE, SCRIPT |

The usual aliases work (L, C, TR, F, DLI, EXT, ...), as do keyword abbreviations from their capitals (`CE` for `CEnter`).

## Limits

- Solids have planar faces. Curved surfaces are facets, so SAT import refuses curved ACIS geometry.
- DXF R2013 and later store solids as binary SAB, which gnomon does not read: those 3DSOLIDs are skipped and counted in the read report. So are entity types it does not model, such as MLINE, IMAGE, TABLE and MULTILEADER.
- Text is drawn in gnomon's own stroke font, not TrueType.
- No DWG, and no graphical interface: the command line, scripts and the library are the ways in.

## License

MIT
