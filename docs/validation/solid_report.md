# gnomon solid module: cross-validation report

Libraries: trimesh 5.2.4, manifold3d 4.0.0, ezdxf 1.4.5, numpy 2.5.5.

## Summary

| check | pass | key number |
|---|---|---|
| cases | yes | 1.5e-14 |
| booleans | yes | 1.7e-15 |
| sections | yes | 1.3e-15 |
| views | yes | 0 |
| sat | yes | 1.5e-14 |
| imports | yes | 5.1e-15 |

## Exported solids against trimesh and closed forms

Every case is checked for gnomon validity, trimesh watertightness, winding consistency and positive volume; volume, area, centroid and the inertia tensor about the centroid are compared with trimesh's integrals of the same triangles. `exact` is the closed-form volume of the polyhedron (not the smooth shape); `smooth gap` is the polyhedron's difference from the smooth shape, a discretisation error, not a defect.

| case | pass | F | E | V | shells | genus | volume | vol err | inertia err | bin STL err | exact err | smooth gap |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| box | yes | 6 | 12 | 8 | 1 | 0 | 6 | 0.0e+00 | 6.8e-17 | 0.0e+00 | 0.0e+00 | 0.00e+00 |
| wedge | yes | 5 | 9 | 6 | 1 | 0 | 1.5 | 0.0e+00 | 0.0e+00 | 0.0e+00 | 0.0e+00 | 0.00e+00 |
| cylinder24 | yes | 26 | 72 | 48 | 1 | 0 | 6.21165708246 | 1.4e-16 | 6.2e-16 | 2.0e-08 | 1.4e-16 | 1.14e-02 |
| cylinder256 | yes | 258 | 768 | 512 | 1 | 0 | 6.28255450187 | 1.4e-14 | 3.6e-15 | 4.1e-09 | 1.4e-14 | 1.00e-04 |
| cone32 | yes | 33 | 64 | 33 | 1 | 0 | 2.08096343484 | 8.5e-16 | 1.1e-15 | 3.7e-08 | 8.5e-16 | 6.41e-03 |
| frustum32 | yes | 34 | 96 | 64 | 1 | 0 | 3.64168601097 | 1.1e-15 | 2.6e-16 | 3.7e-08 | 7.3e-16 | 6.41e-03 |
| pyramid6 | yes | 7 | 12 | 7 | 1 | 0 | 1.29903810568 | 0.0e+00 | 1.7e-16 | 1.8e-08 | 0.0e+00 |  |
| sphere32x16 | yes | 512 | 992 | 482 | 1 | 0 | 4.12194174079 | 1.5e-15 | 1.6e-15 | 2.0e-08 |  | 1.60e-02 |
| torus32x16 | yes | 512 | 1024 | 512 | 1 | 1 | 9.55620275844 | 0.0e+00 | 3.6e-16 | 3.9e-08 |  | 3.18e-02 |
| extrude_hole | yes | 10 | 24 | 16 | 1 | 1 | 22 | 1.6e-16 | 4.3e-16 | 1.6e-16 | 1.6e-16 | 1.61e-16 |
| extrude_ring | yes | 164 | 486 | 324 | 1 | 1 | 10.7939812912 | 1.3e-15 | 5.9e-16 | 1.3e-09 |  | 4.86e-04 |
| extrude_taper | yes | 6 | 12 | 8 | 1 | 0 | 3.336147016 | 0.0e+00 | 1.2e-16 | 2.1e-09 |  |  |
| revolve_rect | yes | 192 | 384 | 192 | 1 | 1 | 9.39788583984 | 3.8e-16 | 1.5e-16 | 1.9e-08 | 1.9e-16 | 2.85e-03 |
| revolve_axis | yes | 120 | 200 | 82 | 1 | 0 | 6.25737860161 | 1.3e-15 | 4.9e-16 | 1.6e-08 | 1.4e-15 | 4.11e-03 |
| revolve_partial | yes | 146 | 292 | 148 | 1 | 0 | 7.04841437988 | 1.4e-15 | 6.6e-16 | 1.9e-08 | 1.5e-15 | 2.85e-03 |
| sweep_bent | yes | 14 | 28 | 16 | 1 | 0 | 1.93547882454 | 0.0e+00 | 3.8e-16 | 2.8e-08 | 1.1e-16 |  |
| loft3 | yes | 24 | 40 | 18 | 1 | 0 | 7.13489727938 | 1.2e-16 | 9.6e-16 | 5.2e-08 |  |  |
| box_minus_cylinder | yes | 54 | 156 | 104 | 1 | 1 | 15.2168428467 | 1.6e-15 | 3.3e-16 | 9.8e-10 | 1.8e-15 |  |
| bracket | yes | 68 | 199 | 132 | 1 | 2 | 38.126088827 | 1.7e-15 | 2.0e-15 | 6.2e-10 |  |  |
| hollow_sphere | yes | 800 | 1544 | 748 | 2 | 0 | 19.2374197085 | 1.4e-14 | 8.0e-15 | 2.2e-08 |  | 7.01e-03 |
| steinmetz3 | yes | 120 | 228 | 110 | 1 | 0 | 4.6574434886 | 1.9e-16 | 1.3e-15 | 9.9e-09 |  | 6.16e-03 |

Maximum relative errors: trimesh volume 1.4e-14, trimesh area 3.5e-15, trimesh centroid 5.1e-16, trimesh inertia 8.0e-15, binary STL volume (f32) 5.2e-08, polygon OBJ volume 1.4e-14, closed-form polyhedral volume 1.4e-14, gnomon round trip volume (ASCII STL, OBJ, SAT) 1.5e-14

## Random booleans against manifold3d

200 seeded pairs (snapped boxes, cylinders and cones on a quarter grid, so many faces are coplanar or touching; spheres; rotated boxes), three operations each: 600 results, 486 non-empty. manifold3d 4.0.0 computes the same operations on the same double-precision triangles.

- max |gnomon − manifold3d| / (vol A + vol B): **1.7e-15**
- max inclusion–exclusion residual (gnomon): **3.3e-15**
- max |trimesh volume − gnomon volume| of result meshes, relative: **1.7e-15**; every non-empty result watertight and consistently wound in trimesh: **yes**
- failures: **0**

## Sections and slices against manifold3d

84 plane cuts (4 planes through each case, axis-aligned and oblique). Section areas are compared with manifold3d's `slice` after moving the plane to z = 0; slices with `split_by_plane`.

- max |section area difference| / bbox diagonal²: **1.3e-15** (2 cuts lie on a face; they are compared with manifold3d's slice just below the plane, gnomon's convention)
- max |slice volume difference| / solid volume: **4.2e-15**; every slice half valid: **yes**
- failures: **0**

## Hidden-line views against an independent ray test

For each view, the feature edges (dihedral angle over 30°) and silhouette edges are found again from trimesh's face adjacency of the same triangles, 10 points are sampled along each, and each point is classed hidden when any triangle, front- or back-facing, covers its image and lies nearer the viewer. A visible point must lie on a gnomon visible segment; a hidden point on a gnomon hidden segment, or under a visible one (gnomon drops hidden lines drawn over by visible ones). `stray` counts gnomon segments whose midpoint lies on no projected edge.

| case | view | visible segs | hidden segs | samples | disagreements | stray |
|---|---|---|---|---|---|---|
| box | top | 4 | 0 | 120 | 0 | 0 |
| box | front | 4 | 0 | 120 | 0 | 0 |
| box | right | 4 | 0 | 120 | 0 | 0 |
| box | iso_se | 9 | 3 | 120 | 0 | 0 |
| box | iso_nw | 9 | 3 | 120 | 0 | 0 |
| cylinder24 | top | 24 | 0 | 480 | 0 | 0 |
| cylinder24 | front | 4 | 0 | 500 | 0 | 0 |
| cylinder24 | right | 4 | 0 | 500 | 0 | 0 |
| cylinder24 | iso_se | 38 | 12 | 500 | 0 | 0 |
| cylinder24 | iso_nw | 38 | 12 | 500 | 0 | 0 |
| sphere32x16 | top | 32 | 0 | 320 | 0 | 0 |
| sphere32x16 | front | 32 | 0 | 320 | 0 | 0 |
| sphere32x16 | right | 32 | 0 | 320 | 0 | 0 |
| sphere32x16 | iso_se | 52 | 0 | 520 | 0 | 0 |
| sphere32x16 | iso_nw | 52 | 0 | 520 | 0 | 0 |
| torus32x16 | top | 64 | 0 | 640 | 0 | 0 |
| torus32x16 | front | 18 | 16 | 960 | 0 | 0 |
| torus32x16 | right | 18 | 16 | 960 | 0 | 0 |
| torus32x16 | iso_se | 72 | 16 | 800 | 0 | 0 |
| torus32x16 | iso_nw | 72 | 16 | 800 | 0 | 0 |
| extrude_hole | top | 8 | 0 | 240 | 0 | 0 |
| extrude_hole | front | 4 | 2 | 240 | 0 | 0 |
| extrude_hole | right | 4 | 2 | 240 | 0 | 0 |
| extrude_hole | iso_se | 14 | 9 | 240 | 0 | 0 |
| extrude_hole | iso_nw | 14 | 9 | 240 | 0 | 0 |
| revolve_partial | top | 6 | 1 | 1540 | 0 | 0 |
| revolve_partial | front | 74 | 0 | 1520 | 0 | 0 |
| revolve_partial | right | 6 | 1 | 1540 | 0 | 0 |
| revolve_partial | iso_se | 106 | 50 | 1560 | 0 | 0 |
| revolve_partial | iso_nw | 109 | 45 | 1540 | 0 | 0 |
| loft3 | top | 23 | 3 | 320 | 0 | 0 |
| loft3 | front | 12 | 0 | 330 | 0 | 0 |
| loft3 | right | 13 | 0 | 320 | 0 | 0 |
| loft3 | iso_se | 17 | 13 | 340 | 0 | 0 |
| loft3 | iso_nw | 17 | 11 | 320 | 0 | 0 |
| box_minus_cylinder | top | 52 | 0 | 1080 | 0 | 0 |
| box_minus_cylinder | front | 4 | 2 | 1100 | 0 | 0 |
| box_minus_cylinder | right | 4 | 2 | 1100 | 0 | 0 |
| box_minus_cylinder | iso_se | 57 | 53 | 1100 | 0 | 0 |
| box_minus_cylinder | iso_nw | 57 | 53 | 1100 | 0 | 0 |
| bracket | top | 32 | 2 | 1450 | 0 | 0 |
| bracket | front | 7 | 4 | 1470 | 0 | 0 |
| bracket | right | 38 | 6 | 1450 | 0 | 0 |
| bracket | iso_se | 79 | 69 | 1470 | 0 | 0 |
| bracket | iso_nw | 74 | 70 | 1470 | 0 | 0 |
| steinmetz3 | top | 44 | 0 | 880 | 0 | 0 |
| steinmetz3 | front | 44 | 0 | 880 | 0 | 0 |
| steinmetz3 | right | 44 | 0 | 880 | 0 | 0 |
| steinmetz3 | iso_se | 30 | 24 | 780 | 0 | 0 |
| steinmetz3 | iso_nw | 30 | 24 | 780 | 0 | 0 |

Samples agreeing: **36760 / 36760** (12271 hidden samples lie under visible lines).

## ACIS SAT against ezdxf

Each SAT file is parsed by ezdxf's ACIS loader; the walk visits every lump, shell, face, loop and coedge, so faces with holes and void shells count. Counts must equal gnomon's validation report (and coedges = 2 × edges); the volume is integrated from the parsed loops. `mesh_from_body` (which reads only first loops and shells) is compared where it applies. ezdxf 1.4.5 cannot load a lump with two shells (Shell.restore_common asks for a record named `next_shell`, entities.py line 332); the validator patches that call to expect `shell`, which is what the file holds. gnomon's SAT text was then stored unchanged in DXF R2010 `3DSOLID` entities with ezdxf (solids.dxf), the file re-read, the ACIS data parsed again and the volumes recomputed: max error 1.5e-14.

| case | pass | faces | loops | edges | vertices | shells | volume err | mesh_from_body err |
|---|---|---|---|---|---|---|---|---|
| box | yes | 6 | 6 | 12 | 8 | 1 | 0.0e+00 | 0.0e+00 |
| wedge | yes | 5 | 5 | 9 | 6 | 1 | 0.0e+00 | 0.0e+00 |
| cylinder24 | yes | 26 | 26 | 72 | 48 | 1 | 1.4e-16 | 1.4e-16 |
| cylinder256 | yes | 258 | 258 | 768 | 512 | 1 | 1.5e-14 | 1.4e-14 |
| cone32 | yes | 33 | 33 | 64 | 33 | 1 | 1.1e-15 | 4.3e-16 |
| frustum32 | yes | 34 | 34 | 96 | 64 | 1 | 1.8e-15 | 7.3e-16 |
| pyramid6 | yes | 7 | 7 | 12 | 7 | 1 | 0.0e+00 | 0.0e+00 |
| sphere32x16 | yes | 512 | 512 | 992 | 482 | 1 | 2.2e-16 | 1.3e-15 |
| torus32x16 | yes | 512 | 512 | 1024 | 512 | 1 | 2.0e-15 | 0.0e+00 |
| extrude_hole | yes | 10 | 12 | 24 | 16 | 1 | 3.2e-16 | (holes or voids) |
| extrude_ring | yes | 164 | 166 | 486 | 324 | 1 | 1.8e-15 | (holes or voids) |
| extrude_taper | yes | 6 | 6 | 12 | 8 | 1 | 0.0e+00 | 0.0e+00 |
| revolve_rect | yes | 192 | 192 | 384 | 192 | 1 | 3.8e-16 | 1.9e-16 |
| revolve_axis | yes | 120 | 120 | 200 | 82 | 1 | 5.7e-16 | 1.3e-15 |
| revolve_partial | yes | 146 | 146 | 292 | 148 | 1 | 2.0e-15 | 1.4e-15 |
| sweep_bent | yes | 14 | 14 | 28 | 16 | 1 | 5.7e-16 | 4.6e-16 |
| loft3 | yes | 24 | 24 | 40 | 18 | 1 | 2.5e-16 | 1.2e-16 |
| box_minus_cylinder | yes | 54 | 56 | 156 | 104 | 1 | 2.3e-16 | (holes or voids) |
| bracket | yes | 68 | 71 | 199 | 132 | 1 | 2.8e-15 | (holes or voids) |
| hollow_sphere | yes | 800 | 800 | 1544 | 748 | 2 | 9.8e-15 | (holes or voids) |
| steinmetz3 | yes | 120 | 120 | 228 | 110 | 1 | 1.9e-16 | 1.9e-16 |

## Foreign files imported by gnomon

Meshes made by trimesh and manifold3d (binary STL, ASCII STL, OBJ), ACIS bodies made by ezdxf (6-digit coordinates and a body transform), ezdxf's re-export of gnomon's SAT files, an STL with every third triangle flipped, and a box with a cubic void. The expected volume is that of the coordinates as written in each file (float32 for binary STL). ezdxf writes 6 significant digits, so its faces are planar only to about 1e-6 and the volume of a SAT file it wrote is defined only to that level: SAT imports pass at 1e-5, all others at 1e-12.

| file | pass | faces | shells | genus | volume err |
|---|---|---|---|---|---|
| ezdxf_cube_minus_sphere.sat | yes | 584 | 1 | 5 | 1.4e-15 |
| ezdxf_icosphere.sat | yes | 320 | 1 | 0 | 3.6e-16 |
| flipped_icosphere.ascii.stl | yes | 320 | 1 | 0 | 3.5e-15 |
| manifold_cube_minus_sphere.ascii.stl | yes | 1032 | 1 | 5 | 1.1e-15 |
| manifold_cube_minus_sphere.bin.stl | yes | 1032 | 1 | 5 | 7.2e-16 |
| manifold_cube_minus_sphere.obj | yes | 1032 | 1 | 5 | 9.0e-16 |
| manifold_three_cylinders.ascii.stl | yes | 564 | 1 | 0 | 5.1e-15 |
| manifold_three_cylinders.bin.stl | yes | 564 | 1 | 0 | 1.4e-15 |
| manifold_three_cylinders.obj | yes | 564 | 1 | 0 | 5.1e-15 |
| reexport_box.sat | yes | 6 | 1 | 0 | 0.0e+00 |
| reexport_box_minus_cylinder.sat | yes | 54 | 1 | 1 | 4.7e-16 |
| reexport_bracket.sat | yes | 72 | 1 | 2 | 6.3e-10 |
| reexport_cone32.sat | yes | 33 | 1 | 0 | 8.5e-16 |
| reexport_cylinder24.sat | yes | 26 | 1 | 0 | 1.4e-16 |
| reexport_cylinder256.sat | yes | 258 | 1 | 0 | 4.5e-15 |
| reexport_extrude_hole.sat | yes | 10 | 1 | 1 | 1.6e-16 |
| reexport_extrude_ring.sat | yes | 164 | 1 | 1 | 0.0e+00 |
| reexport_extrude_taper.sat | yes | 6 | 1 | 0 | 1.3e-16 |
| reexport_frustum32.sat | yes | 66 | 1 | 0 | 2.4e-16 |
| reexport_hollow_sphere.sat | yes | 1472 | 2 | 0 | 5.4e-15 |
| reexport_loft3.sat | yes | 24 | 1 | 0 | 2.5e-16 |
| reexport_pyramid6.sat | yes | 7 | 1 | 0 | 0.0e+00 |
| reexport_revolve_axis.sat | yes | 120 | 1 | 0 | 5.7e-16 |
| reexport_revolve_partial.sat | yes | 146 | 1 | 0 | 1.1e-15 |
| reexport_revolve_rect.sat | yes | 192 | 1 | 1 | 1.3e-15 |
| reexport_sphere32x16.sat | yes | 960 | 1 | 0 | 3.0e-15 |
| reexport_steinmetz3.sat | yes | 120 | 1 | 0 | 1.5e-15 |
| reexport_sweep_bent.sat | yes | 19 | 1 | 0 | 3.5e-07 |
| reexport_torus32x16.sat | yes | 1008 | 1 | 1 | 3.7e-16 |
| reexport_wedge.sat | yes | 5 | 1 | 0 | 0.0e+00 |
| trimesh_annulus.ascii.stl | yes | 320 | 1 | 1 | 1.0e-15 |
| trimesh_annulus.bin.stl | yes | 320 | 1 | 1 | 1.7e-16 |
| trimesh_annulus.obj | yes | 320 | 1 | 1 | 1.0e-15 |
| trimesh_box.ascii.stl | yes | 12 | 1 | 0 | 0.0e+00 |
| trimesh_box.bin.stl | yes | 12 | 1 | 0 | 0.0e+00 |
| trimesh_box.obj | yes | 12 | 1 | 0 | 0.0e+00 |
| trimesh_box_with_void.ascii.stl | yes | 24 | 2 | 0 | 0.0e+00 |
| trimesh_box_with_void.bin.stl | yes | 24 | 2 | 0 | 0.0e+00 |
| trimesh_box_with_void.obj | yes | 24 | 2 | 0 | 0.0e+00 |
| trimesh_capsule.ascii.stl | yes | 576 | 1 | 0 | 1.9e-15 |
| trimesh_capsule.bin.stl | yes | 576 | 1 | 0 | 7.4e-16 |
| trimesh_capsule.obj | yes | 576 | 1 | 0 | 2.4e-15 |
| trimesh_icosphere.ascii.stl | yes | 1280 | 1 | 0 | 5.8e-16 |
| trimesh_icosphere.bin.stl | yes | 1280 | 1 | 0 | 3.9e-16 |
| trimesh_icosphere.obj | yes | 1280 | 1 | 0 | 5.8e-16 |

Max volume error: STL and OBJ **5.1e-15**, SAT written by ezdxf **3.5e-07**.

