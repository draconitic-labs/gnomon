// gnomon for Node: one drawing open at a time per instance.
import { readFileSync } from "node:fs";
import { deflateRawSync } from "node:zlib";

const module = new WebAssembly.Module(readFileSync(new URL("gnomon.wasm", import.meta.url)));
const OP = { open: 1, settings: 2, repair: 4, save: 5, sheet: 6, template: 7, command: 8, fresh: 15, resize: 17 };
export const PAPERS = { A4: [297, 210], A3: [420, 297], A2: [594, 420], A1: [841, 594], LETTER: [279.4, 215.9], TABLOID: [431.8, 279.4], "ARCH C": [609.6, 457.2] };
const UNITS = { mm: [1, 4], in: [25.4, 1], inch: [25.4, 1], cm: [10, 5], m: [1000, 6], ft: [304.8, 2] };

export class Gnomon {
  #w = new WebAssembly.Instance(module, {}).exports;
  report = null;

  #ask(op, data = {}) {
    const bytes = Buffer.isBuffer(data) || data instanceof Uint8Array ? data : Buffer.from(typeof data === "string" ? data : Object.entries(data).flatMap(([k, v]) => (Array.isArray(v) ? v : [v]).map(x => `${k}=${String(x).replace(/[\r\n]+/g, " ")}`)).join("\n"));
    const p = this.#w.input(bytes.length);
    new Uint8Array(this.#w.memory.buffer, p, bytes.length).set(bytes);
    const n = this.#w.call(OP[op]), at = this.#w.output(), out = Buffer.from(this.#w.memory.buffer.slice(at, at + Math.abs(n)));
    if (n < 0) throw new Error(out.toString());
    return out;
  }
  #take(b) { return (this.report = JSON.parse(b.toString())); }

  /** Open the bytes of a DXF. `unit` overrides what the file says or leaves out. */
  open(bytes, { unit } = {}) {
    this.#take(this.#ask("open", bytes));
    if (unit) { if (!UNITS[unit]) throw new Error(`unknown unit ${unit}`); this.settings({ unit }); }
    return this.report;
  }
  /** Start an empty drawing in millimetres, or inches. */
  fresh(unit = "mm") { return this.#take(this.#ask("fresh", { inch: unit === "in" ? 1 : 0 })); }
  settings({ unit, inch = this.report?.inch, gap = 2, roles = {} } = {}) {
    return this.#take(this.#ask("settings", { unit: unit ? UNITS[unit][0] : 0, inch: inch ? 1 : 0, gap, role: Object.entries(roles).map(([n, r]) => `${n}\t${r}`) }));
  }
  /** One AutoCAD-style command, or several on lines of their own. */
  command(line) { return this.#take(this.#ask("command", line + "\n\n")); }
  repair(what = { gaps: 1, doubles: 1, specks: 1, rounds: 1, join: 1 }) { return this.#take(this.#ask("repair", what)); }
  /** Scale the drawing to this width in millimetres. */
  resize(width) { return this.#take(this.#ask("resize", { width })); }
  dxf({ version = "R2000", unit = this.report.inch ? "in" : "mm" } = {}) { return this.#ask("save", { as: "dxf", version, code: UNITS[unit][1] }); }
  svg() { return this.#ask("save", { as: "svg" }); }
  #paper(name) { const p = PAPERS[String(name || (this.report.inch ? "LETTER" : "A4")).toUpperCase()]; if (!p) throw new Error(`unknown paper ${name}; use ${Object.keys(PAPERS).join(", ")}`); return { w: p[0], h: p[1] }; }
  /** The dimensioned sheet as "pdf", "svg" or "dxf". */
  sheet(as, { title = "Part", paper, material, quantity } = {}) {
    const c = this.report.check, show = mm => this.report.inch ? `${+(mm / 25.4).toFixed(3)} in` : `${+mm.toFixed(2)} mm`;
    return this.#ask("sheet", { as, title, dims: 1, ...this.#paper(paper), cell: [...(material ? [`Material\t${material}`] : []), ...(quantity ? [`Quantity\t${quantity}`] : []), `Cut length\t${show(c.cut_length)}`, `Pierces\t${c.pierces}`] });
  }
  /** Full size over as many sheets as it takes, as a PDF. */
  template({ title = "Template", paper } = {}) { return this.#ask("template", { as: "pdf", title, ...this.#paper(paper) }); }
  /** An address that opens this drawing in a browser; null when it's too big for one. */
  link(name = "drawing", tab = "") {
    const code = deflateRawSync(this.dxf(), { level: 9 }).toString("base64url");
    return code.length > 24000 ? null : `https://draconitic.com/gnomon/#name=${encodeURIComponent(name)}${tab ? "&tab=" + tab : ""}&dxf=${code}`;
  }
}

/** The report in a few plain lines. */
export function words(r) {
  const c = r.check, k = r.inch ? 1 / 25.4 : 1, u = r.inch ? "in" : "mm", n = v => +(v * k).toFixed(r.inch ? 3 : 2);
  const out = [`${n(c.width)} x ${n(c.height)} ${u}${c.unit_stated ? "" : " (the file doesn't say its units)"}`, `cut length ${n(c.cut_length)} ${u}, ${c.pierces} pierces, ${c.parts} outline${c.parts === 1 ? "" : "s"}, ${c.holes} hole${c.holes === 1 ? "" : "s"}${c.hole_sizes.length ? ` (${c.hole_sizes.map(([d, m]) => `${m} at ${n(d)}`).join(", ")})` : ""}`];
  for (const f of c.findings) out.push(`${{ problem: "PROBLEM", look: "look at", note: "note" }[f.level]}: ${f.title}. ${f.why}${f.at.length ? ` At ${f.at.slice(0, 5).map(a => `${+a[0].toFixed(3)},${+a[1].toFixed(3)}`).join("  ")}${f.at.length > 5 ? " and more" : ""}.` : ""}`);
  if (r.mended_count) out.push(`note: ${r.mended_count} damaged lines were read past.`);
  if (!c.findings.some(f => f.level === "problem") && c.pierces) out.push("Nothing here stops it being cut.");
  return out.join("\n");
}
