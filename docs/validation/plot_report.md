# gnomon plot validation

27 checks, 27 passed, 0 failed.

| case | quantity | gnomon | reference | deviation | limit | result |
|---|---|---|---|---|---|---|
| sheet PDF | page width, pt (A3 landscape 1190.55) | 1190.55 | 1190.55 | 1.2e-03 | 1e-02 | PASS |
| sheet PDF | page height, pt (841.89) | 841.89 | 841.89 | 2.4e-04 | 1e-02 | PASS |
| sheet PDF | pages | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| sheet PDF | content matrix, points per millimetre (72 / 25.4) | 2.83465 | 2.83465 | 2.9e-10 | 1e-09 | PASS |
| sheet PDF | MuPDF warnings | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| sheet raster | poppler and Inkscape page size equal | 1 | 1 | 0.0e+00 | 0e+00 | PASS |
| sheet raster | page height, px (297 mm at 300 dpi) | 3508 | 3508 | 0.0e+00 | 1e+00 | PASS |
| sheet border | left edge x, mm | 10.033 | 10 | 3.3e-02 | 4e-02 | PASS |
| sheet border | right edge x, mm | 409.998 | 410 | 1.7e-03 | 4e-02 | PASS |
| sheet border | top edge y from the top, mm (297 − 287) | 10.033 | 10 | 3.3e-02 | 4e-02 | PASS |
| sheet border | bottom edge y from the top, mm (297 − 10) | 286.978 | 287 | 2.2e-02 | 4e-02 | PASS |
| sheet circle | centre x, mm | 210 | 210 | 1.6e-04 | 4e-02 | PASS |
| sheet circle | centre y, mm (from the bottom) | 148.5 | 148.5 | 1.1e-04 | 4e-02 | PASS |
| sheet circle | radius, mm | 49.9871 | 50 | 1.3e-02 | 4e-02 | PASS |
| sheet renderers | poppler ink away from MuPDF ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| sheet renderers | MuPDF ink away from poppler ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| sheet renderers | PDF (poppler) ink away from SVG (Inkscape) ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| sheet renderers | SVG (Inkscape) ink away from PDF (poppler) ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| model 1:1 | square width on paper, mm | 99.9913 | 100 | 8.7e-03 | 4e-02 | PASS |
| model 1:1 | PDF ink away from SVG ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| model 1:1 | SVG ink away from PDF ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| bracket sheet | MuPDF warnings | 0 | 0 | 0.0e+00 | 0e+00 | PASS |
| bracket sheet | poppler ink away from MuPDF ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| bracket sheet | MuPDF ink away from poppler ink (> 2 px) | 0 | 0 | 0.0e+00 | 1e-03 | PASS |
| ezdxf vs gnomon | extents aspect ratio (ezdxf / gnomon) | 1.00055 | 1 | 5.5e-04 | 2e-03 | PASS |
| ezdxf vs gnomon | gnomon ink away from ezdxf ink (> 3 px of 1600) | 0 | 0 | 0.0e+00 | 5e-03 | PASS |
| ezdxf vs gnomon | ezdxf ink away from gnomon ink (> 3 px of 1600) | 0 | 0 | 0.0e+00 | 5e-03 | PASS |
