# gnomon command validation

98 checks, 98 passed, 0 failed.

| case | quantity | gnomon | reference | deviation | limit | result |
|---|---|---|---|---|---|---|
| FILLET lines 37° | radius | 15 | 15 | 0.0e+00 | 1e-09 | PASS |
| FILLET lines 37° | centre to line 1 − r | 15 | 15 | 0.0e+00 | 1e-09 | PASS |
| FILLET lines 37° | centre to line 2 − r | 15 | 15 | 0.0e+00 | 1e-09 | PASS |
| FILLET lines 37° | arc start to a line end | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FILLET lines 37° | arc end to a line end | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FILLET lines 37° | tangent length r/tan(θ/2) | 44.8302744411 | 44.8302744411 | 7.1e-15 | 1e-09 | PASS |
| FILLET line–circle | centre to line − r | 10 | 10 | 0.0e+00 | 1e-09 | PASS |
| FILLET line–circle | centre distance − (R + r) | 22 | 22 | 0.0e+00 | 1e-09 | PASS |
| FILLET line–circle | arc end on the line | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FILLET line–circle | arc end on the circle | 12 | 12 | 1.8e-15 | 1e-09 | PASS |
| CHAMFER 10, 6 | first line trimmed to (10, 0) | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| CHAMFER 10, 6 | second line trimmed to (0, 6) | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| CHAMFER 10, 6 | corner removed: nearest end is (0, 6) | 6 | 6 | 0.0e+00 | 1e-09 | PASS |
| CHAMFER 10, 6 | chamfer line from (10, 0) to (0, 6) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| TRIM at a circle | line pieces | 6 | 6 | 0.0e+00 | 0e+00 | PASS |
| TRIM at a circle | new endpoints: | |p − c| − r | | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| TRIM at a circle | length removed | 221.421356237 | 221.421356237 | 0.0e+00 | 1e-09 | PASS |
| EXTEND to an arc | |end| − r | 50 | 50 | 7.1e-15 | 1e-09 | PASS |
| EXTEND to an arc | end off the original line | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| OFFSET outside 4 | Hausdorff to mitred buffer | 1.47708341377e-07 | 0 | 1.5e-07 | 1e-05 | PASS |
| OFFSET outside 4 | area vs 64·38 + π·19²/2 | 2999.05746999 | 2999.05747397 | 1.3e-09 | 1e-08 | PASS |
| OFFSET inside 3 | max | distance to outline − 3 | | 9.99925879874e-08 | 0 | 1.0e-07 | 1e-06 | PASS |
| OFFSET inside 3 | area vs 57·24 + π·12²/2 | 1594.19466855 | 1594.19467106 | 1.6e-09 | 1e-08 | PASS |
| CIRCLE TTR lines | centre to line 1 − r | 9 | 9 | 0.0e+00 | 1e-09 | PASS |
| CIRCLE TTR lines | centre to line 2 − r | 9 | 9 | 0.0e+00 | 1e-09 | PASS |
| CIRCLE TTR line–circle | centre to line − r | 15 | 15 | 0.0e+00 | 1e-09 | PASS |
| CIRCLE TTR line–circle | centre distance − (R + r) | 29 | 29 | 7.1e-15 | 1e-09 | PASS |
| HATCH internal point | area | 1086.90266698 | 1086.90266447 | 2.3e-09 | 1e-07 | PASS |
| DIMLINEAR | ezdxf get_measurement() | 30 | 30 | 0.0e+00 | 1e-09 | PASS |
| DIMALIGNED | ezdxf get_measurement() | 50 | 50 | 0.0e+00 | 1e-09 | PASS |
| DIMANGULAR | ezdxf get_measurement() | 45 | 45 | 0.0e+00 | 1e-09 | PASS |
| DIMRADIUS | ezdxf get_measurement() | 12.5 | 12.5 | 1.8e-15 | 1e-09 | PASS |
| DIMDIAMETER | ezdxf get_measurement() | 25 | 25 | 3.6e-15 | 1e-09 | PASS |
| ARRAY polar 7 | copies | 7 | 7 | 0.0e+00 | 0e+00 | PASS |
| ARRAY polar 7 | max centre error | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| ARRAY rectangular 3×4 | copies | 12 | 12 | 0.0e+00 | 0e+00 | PASS |
| ARRAY rectangular 3×4 | max position error | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| ROTATE + SCALE + MIRROR | start error | 3.5527136788e-15 | 0 | 3.6e-15 | 1e-09 | PASS |
| ROTATE + SCALE + MIRROR | end error | 2.44249065418e-15 | 0 | 2.4e-15 | 1e-09 | PASS |
| MASSPROP region | area | 1086.90266447 | 1086.90266449 | 1.8e-11 | 1e-07 | PASS |
| MASSPROP region | centroid x | 19.16756236 | 19.1675623645 | 2.3e-10 | 1e-07 | PASS |
| MASSPROP region | centroid y | 15.31216411 | 15.3121641133 | 2.2e-10 | 1e-07 | PASS |
| MASSPROP region | Ix = ∫y² dA | 342696.107664 | 342696.107667 | 8.8e-12 | 1e-07 | PASS |
| MASSPROP region | Iy = ∫x² dA | 550313.812925 | 550313.81294 | 2.7e-11 | 1e-07 | PASS |
| MASSPROP region | Ixy = ∫xy dA | 321999.295262 | 321999.295268 | 1.9e-11 | 1e-07 | PASS |
| SUBTRACT block − cylinder | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| SUBTRACT block − cylinder | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| SUBTRACT block − cylinder | volume vs manifold3d | 21744.0017958 | 21744.0017958 | 1.7e-16 | 1e-09 | PASS |
| SUBTRACT block − cylinder | surface area vs manifold3d | 5727.88641394 | 5727.88641394 | 0.0e+00 | 1e-09 | PASS |
| SUBTRACT block − cylinder | genus vs manifold3d | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| SUBTRACT block − cylinder | MASSPROP volume | 21744.0017958 | 21744.0017958 | 1.2e-13 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP surface area | 5727.88641394 | 5727.88641394 | 7.0e-13 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP centroid X | 19.16997865 | 19.1699786542 | 4.2e-09 | 1e-06 | PASS |
| SUBTRACT block − cylinder | MASSPROP Ixx (origin) | 9754085.88187 | 9754085.88187 | 1.9e-16 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP centroid Y | 15.311258 | 15.3112580047 | 4.7e-09 | 1e-06 | PASS |
| SUBTRACT block − cylinder | MASSPROP Iyy (origin) | 13910247.0312 | 13910247.0312 | 2.7e-16 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP centroid Z | 10 | 10 | 0.0e+00 | 1e-06 | PASS |
| SUBTRACT block − cylinder | MASSPROP Izz (origin) | 17865932.4342 | 17865932.4342 | 2.1e-16 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP product XY | 6441984.6034 | 6441984.6034 | 1.4e-16 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP product YZ | 3329280.2155 | 3329280.2155 | 1.1e-15 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP product ZX | 4168320.50284 | 4168320.50284 | 5.6e-16 | 1e-07 | PASS |
| SUBTRACT block − cylinder | MASSPROP principal moments | 8.77185769681e-16 | 0 | 8.8e-16 | 1e-07 | PASS |
| 3DSOLID in DXF | volume, ezdxf ACIS parse | 21744.0017958 | 21744.0017958 | 1.7e-16 | 1e-09 | PASS |
| SAT export | volume, ezdxf ACIS parse | 21744.0017958 | 21744.0017958 | 1.7e-16 | 1e-09 | PASS |
| OBJ export | volume, trimesh | 21744.0017958 | 21744.0017958 | 0.0e+00 | 1e-09 | PASS |
| SAT import | volume after round trip | 21744.0017958 | 21744.0017958 | 0.0e+00 | 1e-09 | PASS |
| OBJ import | volume after round trip | 21744.0017958 | 21744.0017958 | 0.0e+00 | 1e-09 | PASS |
| UNION block + sphere | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| UNION block + sphere | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| UNION block + sphere | volume vs manifold3d | 27595.3657509 | 27595.3657509 | 1.3e-16 | 1e-09 | PASS |
| UNION block + sphere | surface area vs manifold3d | 5652.38445329 | 5652.38445329 | 1.6e-16 | 1e-09 | PASS |
| INTERSECT crossed cylinders | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| INTERSECT crossed cylinders | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| INTERSECT crossed cylinders | volume vs manifold3d | 5312.30587017 | 5312.30587017 | 1.7e-16 | 1e-09 | PASS |
| INTERSECT crossed cylinders | volume vs 16r³/3 (faceted) | 5312.30587017 | 5333.33333333 | 3.9e-03 | 2e-02 | PASS |
| SLICE 3 points | parts | 2 | 2 | 0.0e+00 | 0e+00 | PASS |
| SLICE 3 points | volumes vs manifold3d | 3.03164900591e-16 | 0 | 3.0e-16 | 1e-12 | PASS |
| SECTION z = 10 | area vs manifold3d slice | 1087.20008979 | 1087.20008979 | 0.0e+00 | 1e-09 | PASS |
| SECTION z = 10 | symmetric difference vs manifold3d slice | 1.50157664081e-14 | 0 | 1.5e-14 | 1e-09 | PASS |
| EXTRUDE slot 15 | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| EXTRUDE slot 15 | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| EXTRUDE slot 15 | volume vs (60·30 + π·15²/2)·15 | 32301.2489513 | 32301.4376029 | 5.8e-06 | 1e-04 | PASS |
| REVOLVE ring 360° | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| REVOLVE ring 360° | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| REVOLVE ring 360° | volume vs π(20² − 10²)·30 | 28273.9574486 | 28274.3338823 | 1.3e-05 | 1e-04 | PASS |
| SWEEP circle along polyline | watertight (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| SWEEP circle along polyline | consistent winding (trimesh) | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| SWEEP circle along polyline | volume vs πr²·L (mitred joints) | 1507.93616282 | 1507.96447372 | 1.9e-05 | 1e-04 | PASS |
| FLATSHOT front | outline off visible lines (max) | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FLATSHOT front | hidden lines | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT front | hidden lines outside the outline | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FLATSHOT front | hidden x-range vs hole silhouette | 0 | 0 | 0.0e+00 | 1e-09 | PASS |
| FLATSHOT Front vs ray casting | visible samples not on visible lines (of 602) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT Front vs ray casting | hidden samples not on hidden lines (of 2086) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT Right vs ray casting | visible samples not on visible lines (of 428) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT Right vs ray casting | hidden samples not on hidden lines (of 1856) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT SEiso vs ray casting | visible samples not on visible lines (of 1703) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| FLATSHOT SEiso vs ray casting | hidden samples not on hidden lines (of 1237) | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
