# Solid module: validation results

Last run on 2026-12-10 against the release build on `main`. The full report is in
[docs/validation/solid_report.md](../docs/validation/solid_report.md); running the steps below
writes a fresh one to `validation/out/solid_report.md`.

## How to run

From the repository root, with the Python environment of [docs/VALIDATION.md](../docs/VALIDATION.md):

```sh
cargo test --lib                                         # unit and property tests
cargo build --release --example solid_validate
SV=target/release/examples/solid_validate                # or under CARGO_TARGET_DIR
PY="$HOME/.cache/gnomon-validate/venv/bin/python -I"
$SV validation/out/solid                                 # gnomon exports
$PY validation/solid_validate.py prepare                 # foreign inputs
$SV validation/out/solid                                 # gnomon imports them
$PY validation/solid_validate.py check                   # compare, write the report
```

## Rust tests

62 tests in `solid` (50) and `io` (12), all passing, among them:

- every primitive, sweep and boolean result passes `validate()` (closed, manifold, oriented, no degenerate faces, positive volume);
- closed-form polyhedral volumes: n-gon cylinder `(n/2) r² sin(2π/n) h`, cone and frustum `h/3 (A0 + A1 + √(A0 A1))`, UV sphere as a sum of frusta, torus and revolve by Pappus on the n-gon, mitred sweep `area × path length`, to ~1e-14 relative, and convergence to the smooth shapes;
- inclusion–exclusion `vol(A∪B) + vol(A∩B) = vol(A) + vol(B)` and `vol(A−B) = vol(A) − vol(A∩B)` at 1e-9 relative on 1500 seeded random pairs (671 overlapping; snapped boxes, cylinders, cones on a quarter grid, so many faces coplanar or touching), 40 chains of 6 mixed operations, 150 rotated cylinder/sphere/cone/torus pairs, coaxial and concentric cases, offsets from 0 to 1e-6 around touching, and coordinates near 1e6. No boolean in these tests needed the fallback tolerances;
- box and cylinder inertia in closed form, principal axes of rotated boxes, transforms (mirror included) preserving volume;
- sections through vertices (cone apex, revolved axis, sphere equator), slices adding up to the whole;
- hidden lines: box views (4 visible lines, iso 9 visible and 3 hidden), facet edges suppressed on cylinders, hidden hole silhouettes, visibility changing where a silhouette corner touches an edge;
- STL, OBJ, SAT round trips (SAT bit-exact coordinates), voids, holes, several lumps, sequence numbers, body transforms, flipped triangles.

## Cross-validation (independent libraries)

trimesh 5.2.4, manifold3d 4.0.0, ezdxf 1.4.5.

| check | cases | result | max error |
|---|---|---|---|
| exported meshes vs trimesh: watertight, winding, volume, area, centroid, inertia tensor | 21 solids | all pass | 1.5e-14 relative |
| closed-form polyhedral volumes | 13 solids | all pass | 1.4e-14 relative |
| binary STL (float32) through trimesh's loader | 21 | all watertight | 5.2e-8 (float32 rounding) |
| random booleans vs manifold3d on the same triangles | 200 pairs × 3 ops (486 non-empty) | 0 failures | 1.7e-15 of vol A + vol B |
| boolean results watertight and consistently wound in trimesh | 486 | all | |
| section areas vs manifold3d `slice` | 84 cuts | all pass | 1.3e-15 of bbox diagonal² |
| slice volumes vs manifold3d `split_by_plane` | 84 cuts | all pass | 4.2e-15 relative |
| hidden lines vs independent ray test of sampled feature and silhouette edges | 50 views, 36760 samples | 0 disagreements, 0 stray segments | |
| SAT parsed by ezdxf: face, loop, edge, vertex, shell counts, coedges = 2 × edges | 21 | all equal | |
| SAT volume integrated from ezdxf's parse (holes and voids included) | 21 | all pass | 1.5e-14 relative |
| SAT stored in DXF R2010 3DSOLID by ezdxf, re-read | 21 | all pass | 1.5e-14 relative |
| gnomon importing trimesh/manifold3d STL (binary, ASCII) and OBJ, a void, flipped triangles | 22 files | all valid, shells right | 5.1e-15 relative |
| gnomon importing ezdxf-written SAT (6-digit coordinates, body transform) | 23 files | all valid | 3.5e-7 (ezdxf's 6-digit rounding) |

Found along the way: ezdxf 1.4.5 cannot load any ACIS lump with more than one shell
(`Shell.restore_common` reads the next-shell pointer with `restore_entity("next_shell", …)`,
which requires a record type ending in `next_shell`; entities.py line 332). The validator
patches that one call. gnomon's files follow the format: a void shell sits in the lump of
the shell around it.

## Known limitations

- Faceted geometry only: curved surfaces are approximated by planar facets chosen by
  segment count or chord tolerance; SAT export writes `plane-surface` and `straight-curve`
  only, and SAT import refuses curved surfaces and edges.
- Booleans decide intersections with a tolerance (1e-9 of the model size, retried at 1e-7
  and 1e-11 if the result fails validation), not exact arithmetic; features smaller than
  the tolerance merge.
- Hidden-line projection is orthographic only; it tests visibility at piece midpoints
  after splitting at silhouette crossings, so it relies on the solid being closed.
- Imported meshes must be closed for `validate()` to pass; open STL/OBJ meshes are read
  but reported as not closed. Vertices are merged only when their coordinates are identical.
- Binary STL stores float32, so a binary round trip changes coordinates at ~1e-7.
