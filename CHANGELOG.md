## Unreleased

- `gnomon check` mentions corners whose ends are a hair apart (0.004 to 0.01 mm). They count as closed, and `--fix` joins them.
- Lengths under 0.01 in are shown to four decimals.

## 0.2.0

- `gnomon check` finds what would stop a DXF being cut: gaps, lines drawn twice, specks, crossing shapes, text that isn't lines, loose middles, a sheet edge drawn round the parts. It measures size, cut length, pierces and holes. `--fix` writes a repaired copy.
- `gnomon sheet` makes a dimensioned drawing of a flat part, as PDF, SVG or DXF.
- `gnomon template` prints a part at full size over as many sheets of paper as it takes.
- The same program runs in a browser at https://draconitic.com/gnomon/, and as a Node package with a command, a library and an MCP server.
