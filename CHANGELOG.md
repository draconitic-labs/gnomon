## 0.2.0

- `gnomon check` finds what would stop a DXF being cut: gaps, lines drawn twice, specks, crossing shapes, text that isn't lines, loose middles, a sheet edge drawn round the parts. It measures size, cut length, pierces and holes. `--fix` writes a repaired copy.
- `gnomon sheet` makes a dimensioned drawing of a flat part, as PDF, SVG or DXF.
- `gnomon template` prints a part at full size over as many sheets of paper as it takes.
- The same program runs in a browser at https://draconitic.com/gnomon/, and as a Node package with a command, a library and an MCP server.
