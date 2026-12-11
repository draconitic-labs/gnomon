# gnomon DXF validation

## gnomon writes, ezdxf reads

| file | ezdxf audit errors | audit fixes |
|---|---|---|
| gnomon_sample_R12.dxf | 0 | 0 |
| gnomon_sample_R2000.dxf | 0 | 0 |
| gnomon_sample_R2007.dxf | 0 | 0 |

Geometry, ezdxf flattening against gnomon's, per entity (symmetric Hausdorff distance):

| file | entities | largest deviation (type, its limit) | largest among other types | result |
|---|---|---|---|---|
| gnomon_sample_R12.dxf | 27 | 9.97e-05 (INSERT, limit 0.002) | 3.18e-14 | PASS |
| gnomon_sample_R2000.dxf | 18 | 5.67e-03 (LEADER, limit 0.01) | 9.97e-05 | PASS |
| gnomon_sample_R2007.dxf | 18 | 5.67e-03 (LEADER, limit 0.01) | 9.97e-05 | PASS |

3D solid volume as ezdxf computes it from the file, against the exact volume of the sample (block minus 48-sided prism):

| file | ezdxf volume | exact volume | relative difference | result |
|---|---|---|---|---|
| gnomon_sample_R12.dxf | 19990.23537 | 19990.23538 | 1.7e-14 | PASS |
| gnomon_sample_R2000.dxf | 19990.23538 | 19990.23538 | 1.8e-16 | PASS |
| gnomon_sample_R2007.dxf | 19990.23538 | 19990.23538 | 1.8e-16 | PASS |

## ezdxf writes, gnomon reads

| file | entities | largest deviation (type, its limit) | largest among other types | result |
|---|---|---|---|---|
| ezdxf_R12.dxf | 26 | 9.99e-05 (CIRCLE, limit 0.002) | 9.95e-05 | PASS |
| ezdxf_R2000.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2000_binary.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2004.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2007.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2010.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2013.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2018.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |
| ezdxf_R2018_binary.dxf | 42 | 3.97e-04 (LEADER, limit 0.01) | 1.42e-04 | PASS |

## ezdxf file -> gnomon -> DXF, audited by ezdxf

| file | audit errors | audit fixes | geometry vs original | limit | result |
|---|---|---|---|---|---|
| regen_R12_as_R12.dxf | 0 | 0 | 1.30e-03 | 2.00e-03 | PASS |
| regen_R12_as_R2000.dxf | 0 | 0 | 9.99e-05 | 2.00e-03 | PASS |
| regen_R12_as_R2007.dxf | 0 | 0 | 9.99e-05 | 2.00e-03 | PASS |
| regen_R2000_as_R12.dxf | 0 | 0 | 4.35e-03 | 4.59e-03 | PASS |
| regen_R2000_as_R2000.dxf | 0 | 0 | 1.42e-04 | 2.00e-03 | PASS |
| regen_R2000_as_R2007.dxf | 0 | 0 | 1.42e-04 | 2.00e-03 | PASS |
| regen_R2018_as_R12.dxf | 0 | 0 | 4.35e-03 | 4.59e-03 | PASS |
| regen_R2018_as_R2000.dxf | 0 | 0 | 1.42e-04 | 2.00e-03 | PASS |
| regen_R2018_as_R2007.dxf | 0 | 0 | 1.42e-04 | 2.00e-03 | PASS |

**ALL PASS** (deviation limit 0.002 drawing units, LEADER 0.01 for the arrowhead shape; R12 rewrites: 1e-4 of the size of each ellipse, spline and tilted circle or arc, which R12 stores as polylines; reference flattening tolerance 0.0001).
