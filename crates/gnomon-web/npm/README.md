# gnomon-dxf

Finds what would stop a DXF being cut, repairs it, puts dimensions on it, and prints it full size. It also draws flat parts from commands. The program is [gnomon](https://github.com/draconitic-labs/gnomon) compiled to WebAssembly, with no other packages. Files stay on your computer.

[Open a DXF in the browser instead](https://draconitic.com/gnomon/).

```
npm install -g https://github.com/draconitic-labs/gnomon/releases/latest/download/gnomon-dxf.tgz --allow-remote=root

gnomon-dxf check part.dxf
gnomon-dxf repair part.dxf part-repaired.dxf
gnomon-dxf sheet part.dxf part.pdf
gnomon-dxf template part.dxf full-size.pdf --paper LETTER
gnomon-dxf draw plate.dxf "RECTANG F 5 0,0 100,60" "CIRCLE 50,30 D 20"
```

`check` exits with 1 when a file has a problem, so it can stand guard in a script.

## With Claude and other MCP clients

[gnomon.mcpb](https://github.com/draconitic-labs/gnomon/releases/latest/download/gnomon.mcpb) installs in Claude Desktop when you open it. For other clients, install the package as above and add:

```json
{ "mcpServers": { "gnomon": { "command": "gnomon-dxf", "args": ["mcp"] } } }
```

| Tool | What it does |
|---|---|
| `check_dxf` | Size, cut length, pierces, hole sizes, and each problem with where it is |
| `repair_dxf` | Closes gaps, removes doubled lines and specks, writes a new file |
| `draw_part` | Draws a part from commands; writes a DXF and a dimensioned PDF |
| `dimension_dxf` | A dimensioned drawing as PDF, SVG or DXF |
| `print_full_size` | A 1:1 PDF over as many sheets as it takes |

Each answer carries a link that opens the drawing in a browser. The drawing is inside the link itself, after the `#`, which browsers don't send to the server.

## From JavaScript

```js
import { readFileSync, writeFileSync } from "node:fs";
import { Gnomon } from "gnomon-dxf";

const g = new Gnomon();
const { check } = g.open(readFileSync("part.dxf"));
console.log(check.cut_length, check.findings);   // millimetres
g.repair();
writeFileSync("part-repaired.dxf", g.dxf());
```

MIT licence.
