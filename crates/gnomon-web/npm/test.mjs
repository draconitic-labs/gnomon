// Every part with a known answer measures right through the package, and the server answers.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { Gnomon } from "./gnomon.mjs";

const parts = fileURLToPath(new URL("../../gnomon/tests/parts/", import.meta.url)), cli = fileURLToPath(new URL("cli.mjs", import.meta.url));
const near = (a, b, why) => assert.ok(Math.abs(a - b) <= 0.02 + 1e-4 * Math.abs(b), `${why}: ${a}, not ${b}`);
let n = 0;
for (const row of readFileSync(join(parts, "answers.tsv"), "utf8").trim().split(/\r?\n/).slice(1)) {
  const [file, unit, w, h, cut, paths] = row.split("\t"), k = unit === "in" ? 25.4 : 1;
  const { check: c } = new Gnomon().open(readFileSync(join(parts, file)));
  near(c.width, w * k, file + " width"); near(c.height, h * k, file + " height"); near(c.cut_length, cut * k, file + " cut");
  assert.equal(c.pierces, +paths, file + " pierces"); n++;
}
const dir = mkdtempSync(join(tmpdir(), "gnomon-"));
try {
  const call = (id, name, args) => ({ jsonrpc: "2.0", id, method: "tools/call", params: { name, arguments: args } });
  const asked = [
    { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "test", version: "1" } } },
    { jsonrpc: "2.0", method: "notifications/initialized" },
    { jsonrpc: "2.0", id: 2, method: "tools/list" },
    call(3, "draw_part", { out: join(dir, "plate.dxf"), commands: ["RECTANG F 5 0,0 100,60", "CIRCLE 50,30 D 20"] }),
    call(4, "check_dxf", { path: join(dir, "plate.dxf") }),
    call(5, "repair_dxf", { path: join(parts, "17-small-gap.dxf"), out: join(dir, "mended.dxf") }),
    call(6, "dimension_dxf", { path: join(dir, "plate.dxf"), out: join(dir, "sheet.svg") }),
    call(7, "print_full_size", { path: join(dir, "plate.dxf"), out: join(dir, "full.pdf") }),
    call(8, "draw_part", { out: join(dir, "no.dxf"), commands: ["CIRKLE 1,1 2"] }),
    call(9, "check_dxf", { path: join(dir, "missing.dxf") }),
  ];
  const r = spawnSync(process.execPath, [cli, "mcp"], { input: asked.map(m => JSON.stringify(m)).join("\n") + "\n", encoding: "utf8" });
  const said = Object.fromEntries(r.stdout.trim().split("\n").map(l => JSON.parse(l)).map(m => [m.id, m.result]));
  assert.equal(said[1].serverInfo.name, "gnomon"); assert.equal(said[2].tools.length, 5);
  for (const [id, has] of [[3, "374.25 mm, 2 pierces"], [4, "100 x 60 mm"], [5, "Nothing here stops it"], [6, "sheet.svg"], [7, "full.pdf"]]) { assert.ok(!said[id].isError, said[id].content[0].text); assert.ok(said[id].content[0].text.includes(has), said[id].content[0].text); }
  assert.ok(said[8].isError && said[9].isError);
  for (const f of ["plate.pdf", "full.pdf"]) assert.equal(readFileSync(join(dir, f)).subarray(0, 5).toString(), "%PDF-");
} finally { rmSync(dir, { recursive: true }); }
console.log(`${n} parts and 5 tools right`);
