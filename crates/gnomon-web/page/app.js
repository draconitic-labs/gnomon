// The page around gnomon. The program itself runs in worker.js; nothing leaves the browser.
(() => {
  "use strict";
  const $ = id => document.getElementById("gn-" + id);
  const tool = $("tool");
  if (!tool) return;
  const base = new URL(".", document.currentScript.src);
  const own = window.GNOMON || { worker: new URL("worker.js", base) + document.currentScript.src.replace(/^[^?]*/, ""), wasm: new URL("gnomon.wasm", base) + document.currentScript.src.replace(/^[^?]*/, ""), samples: new URL("samples/", base) + "" };
  const text = new TextDecoder(), bytesOf = new TextEncoder();
  const make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };

  // ---- the engine ----
  const OP = { open: 1, settings: 2, geometry: 3, repair: 4, save: 5, sheet: 6, template: 7, command: 8, undo: 9, redo: 10, snap: 11, pick: 12, erase: 13, dimension: 14, fresh: 15, tiles: 16, resize: 17 };
  const engine = {
    n: 0, wait: new Map(),
    start() {
      this.w = new Worker(own.worker);
      this.w.onmessage = ({ data }) => { const p = this.wait.get(data.id); this.wait.delete(data.id); if (!p) return; if (data.ok) p[0](data.out); else p[1](Object.assign(new Error(data.text), { lost: data.lost })); };
      this.w.onerror = e => { for (const p of this.wait.values()) p[1](new Error("gnomon didn’t load" + (e.message ? ": " + e.message : "."))); this.wait.clear(); };
      this.w.postMessage({ src: own.wasm });
    },
    ask(op, data = "") {
      const id = ++this.n, bytes = typeof data === "string" ? bytesOf.encode(data) : data instanceof Uint8Array ? data : bytesOf.encode(Object.entries(data).flatMap(([k, v]) => Array.isArray(v) ? v.map(x => k + "=" + x) : [k + "=" + String(v).replace(/[\r\n]+/g, " ")]).join("\n"));
      return new Promise((a, b) => { this.wait.set(id, [a, b]); this.w.postMessage({ id, op: OP[op], bytes }); });
    },
    async json(op, data) { return JSON.parse(text.decode(await this.ask(op, data))); },
    stop() { this.w.terminate(); for (const p of this.wait.values()) p[1](Object.assign(new Error("Stopped."), { stopped: true })); this.wait.clear(); this.start(); },
  };
  engine.start();

  // ---- what is open ----
  const doc = { name: "", bytes: null, sample: false, changed: false, report: null, unit: 0, gap: 2, roles: {}, inch: false };
  let mode = "pick", tab = "check", shown = { kind: "", i: 0 }, shape = null, picked = null, pts = [], snapAt = null, tiles = [];

  const IN = 25.4;
  const num = (mm, places = doc.inch ? 3 : 2) => { const v = doc.inch ? mm / IN : mm; return String(+v.toFixed(places)).replace(/^-0$/, "0"); };
  const u = () => doc.inch ? "in" : "mm";
  const len = mm => num(mm) + " " + u();
  const area = mm2 => doc.inch ? +(mm2 / IN / IN).toFixed(2) + " in²" : mm2 >= 1e6 ? +(mm2 / 1e6).toFixed(3) + " m²" : +(mm2 / 100).toFixed(2) + " cm²";
  const many = (n, one, more) => n + " " + (n === 1 ? one : more || one + "s");
  const typed = s => { const v = parseFloat(String(s).replace(",", ".")); return Number.isFinite(v) ? v : null; };
  const toMm = v => doc.inch ? v * IN : v;
  const say = t => { $("readout").textContent = t; };

  // ---- the view ----
  const canvas = $("canvas"), stage = $("stage"), ctx = canvas.getContext("2d");
  const view = { s: 1, x: 0, y: 0, w: 1, h: 1, fit: 1 };
  const css = getComputedStyle(document.documentElement), ink = {};
  const inks = () => { for (const [k, v] of Object.entries({ cut: "--gn-cut", part: "--gn-part", mark: "--gn-mark", note: "--gn-note", wrong: "--gn-wrong", look: "--gn-look", pick: "--gn-pick", paper: "--gn-stage" })) ink[k] = css.getPropertyValue(v).trim() || "#ccc"; };
  inks();
  // WebKit can run this before the stylesheet has arrived.
  if (document.readyState !== "complete") addEventListener("load", () => { inks(); redraw(); });
  const GROUPS = ["part", "outline", "hole", "open", "mark", "note", "doubled", "speck", "words", "fill"];

  // The program sends path operations as 32-bit numbers measured from a nearby origin.
  function paths(buf, from = 0) {
    const o = new Float64Array(buf.slice(from, from + 16)), f = new Float32Array(buf.slice(from + 16)), n = new Uint32Array(f.buffer), out = { ox: o[0], oy: o[1] };
    for (let i = 0; i < f.length;) {
      const p = new Path2D(), end = i + 2 + n[i + 1];
      out[GROUPS[f[i]]] = p;
      if (end === i + 2) out[GROUPS[f[i]]] = null;
      for (i += 2; i < end;) switch (f[i]) {
        case 0: p.moveTo(f[i + 1], f[i + 2]); i += 3; break;
        case 1: p.lineTo(f[i + 1], f[i + 2]); i += 3; break;
        case 2: p.arc(f[i + 1], f[i + 2], f[i + 3], f[i + 4], f[i + 5], f[i + 6] === 1); i += 7; break;
        default: p.closePath(); i++;
      }
    }
    return out;
  }
  const toScreen = (x, y) => [view.w / 2 + (x - view.x) * view.s, view.h / 2 - (y - view.y) * view.s];
  const toWorld = (x, y) => [view.x + (x - view.w / 2) / view.s, view.y - (y - view.h / 2) / view.s];

  let queued = false;
  const redraw = () => { if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; paint(); }); } };
  function paint() {
    const d = devicePixelRatio || 1;
    ctx.setTransform(d, 0, 0, d, 0, 0);
    ctx.clearRect(0, 0, view.w, view.h);
    if (!shape) return;
    const under = g => { const [x, y] = toScreen(g.ox, g.oy), a = view.s * d; ctx.setTransform(a, 0, 0, -a, x * d, y * d); };
    const line = (p, color, px, dash = []) => { if (!p) return; ctx.strokeStyle = color; ctx.lineWidth = px / view.s; ctx.setLineDash(dash.map(v => v / view.s)); ctx.stroke(p); };
    under(shape);
    ctx.lineCap = ctx.lineJoin = "round";
    if (shape.part) { ctx.fillStyle = ink.part; ctx.fill(shape.part, "evenodd"); }
    if (shape.fill) { ctx.fillStyle = ink.note; ctx.globalAlpha = 0.35; ctx.fill(shape.fill, "evenodd"); ctx.globalAlpha = 1; }
    line(shape.note, ink.note, 1);
    line(shape.mark, ink.mark, 1.25);
    line(shape.words, ink.mark, 1.25);
    line(shape.doubled, ink.wrong, 4.5);
    line(shape.outline, ink.cut, 1.5);
    line(shape.hole, ink.cut, 1.5);
    line(shape.open, ink.wrong, 1.75);
    line(shape.speck, ink.wrong, 2);
    if (picked) { under(picked); line(picked.outline, ink.pick, 3.5); }
    ctx.setTransform(d, 0, 0, d, 0, 0);
    ctx.setLineDash([]);
    if (tab === "print") for (const t of tiles) {
      const [x0, y1] = toScreen(t[0], t[1]), [x1, y0] = toScreen(t[2], t[3]);
      ctx.strokeStyle = ink.look; ctx.lineWidth = 1; ctx.strokeRect(x0, y0, x1 - x0, y1 - y0);
    }
    if (tab === "check") rings();
    marks();
  }
  function rings() {
    for (const f of doc.report?.check.findings || []) {
      if (f.level === "note" && shown.kind !== f.kind || !f.at.length) continue;
      const on = shown.kind === f.kind;
      f.at.forEach((a, i) => {
        const here = on && shown.i === i;
        if (f.at.length > 200 && !on) return;
        const [x0, y0] = toScreen(a[0], a[1]), [x1, y1] = a.length > 2 ? toScreen(a[2], a[3]) : [x0, y0];
        const x = (x0 + x1) / 2, y = (y0 + y1) / 2, r = Math.min(Math.max(here ? 14 : 8, Math.hypot(x1 - x0, y1 - y0) / 2 + 6), here ? 60 : 8);
        if (x < -20 || y < -20 || x > view.w + 20 || y > view.h + 20) return;
        ctx.beginPath(); ctx.arc(x, y, r, 0, 7);
        ctx.strokeStyle = f.level === "problem" ? ink.wrong : ink.look; ctx.lineWidth = here ? 2.5 : 1.25; ctx.stroke();
      });
    }
  }
  function marks() {
    const dot = (p, r = 4) => { const [x, y] = toScreen(p.x, p.y); ctx.beginPath(); ctx.arc(x, y, r, 0, 7); ctx.stroke(); };
    ctx.strokeStyle = ink.pick; ctx.lineWidth = 1.5;
    pts.forEach(p => dot(p));
    if (snapAt && mode !== "pick") { const [x, y] = toScreen(snapAt.x, snapAt.y); snapAt.kind === "on line" ? dot(snapAt, 3) : ctx.strokeRect(x - 5, y - 5, 10, 10); }
    if (pts.length === 1 && snapAt || pts.length === 2) {
      const [a, b] = [pts[0], pts[1] || snapAt];
      ctx.beginPath(); ctx.moveTo(...toScreen(a.x, a.y)); ctx.lineTo(...toScreen(b.x, b.y)); ctx.setLineDash([4, 4]); ctx.stroke(); ctx.setLineDash([]);
    }
  }
  function resize() {
    const r = stage.getBoundingClientRect(), d = devicePixelRatio || 1, whole = Math.abs(view.s - view.fit) < 1e-9 * view.s;
    if (!r.width || !r.height) return;
    [view.w, view.h] = [r.width, r.height];
    canvas.width = Math.round(r.width * d); canvas.height = Math.round(r.height * d);
    if (whole) fit(); else redraw();
  }
  function fit() {
    const b = extent();
    if (!b) return redraw();
    const pad = Math.min(48, view.w * 0.07);
    view.s = view.fit = Math.max(Math.min((view.w - 2 * pad) / Math.max(b[2] - b[0], 1e-9), (view.h - 2 * pad - 24) / Math.max(b[3] - b[1], 1e-9)), 1e-9);
    if (b[2] - b[0] < 1e-9 && b[3] - b[1] < 1e-9) view.s = view.fit = 10;
    view.x = (b[0] + b[2]) / 2; view.y = (b[1] + b[3]) / 2;
    redraw();
  }
  function extent() {
    if (tab === "print" && tiles.length) return tiles.reduce((a, t) => [Math.min(a[0], t[0]), Math.min(a[1], t[1]), Math.max(a[2], t[2]), Math.max(a[3], t[3])], [Infinity, Infinity, -Infinity, -Infinity]);
    return doc.report?.extent || null;
  }
  function zoom(k, x = view.w / 2, y = view.h / 2) {
    const [wx, wy] = toWorld(x, y);
    view.s = Math.min(Math.max(view.s * k, view.fit / 20), view.fit * 1e6);
    view.x = wx - (x - view.w / 2) / view.s; view.y = wy + (y - view.h / 2) / view.s;
    redraw();
  }
  function goTo(a) {
    const two = a.length > 2, gap = two ? Math.hypot(a[2] - a[0], a[3] - a[1]) : 0;
    view.x = two ? (a[0] + a[2]) / 2 : a[0]; view.y = two ? (a[1] + a[3]) / 2 : a[1];
    view.s = gap > 0 ? Math.max(Math.min(36 / gap, view.fit * 40), view.fit) : view.fit * 5;
    redraw();
  }
  new ResizeObserver(resize).observe(stage);

  // ---- pointing ----
  const fingers = new Map();
  let drag = null, pinch = 0, asking = false, wanted = null;
  const at = e => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  canvas.addEventListener("pointerdown", e => {
    canvas.setPointerCapture(e.pointerId); fingers.set(e.pointerId, at(e));
    if (fingers.size === 1) drag = { from: at(e), moved: false }; else drag && (drag.moved = true);
    pinch = 0;
  });
  canvas.addEventListener("pointermove", e => {
    const p = at(e), was = fingers.get(e.pointerId);
    if (!was) { hover(p); return; }
    fingers.set(e.pointerId, p);
    if (fingers.size === 2) {
      const [a, b] = [...fingers.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]);
      if (pinch) zoom(d / pinch, (a[0] + b[0]) / 2, (a[1] + b[1]) / 2);
      pinch = d;
    }
    if (drag && Math.hypot(p[0] - drag.from[0], p[1] - drag.from[1]) > 4) drag.moved = true;
    if (drag?.moved) { view.x -= (p[0] - was[0]) / view.s / fingers.size; view.y += (p[1] - was[1]) / view.s / fingers.size; redraw(); }
  });
  const lift = e => {
    const p = at(e), click = drag && !drag.moved && fingers.size === 1 && e.type === "pointerup";
    fingers.delete(e.pointerId); pinch = 0;
    if (!fingers.size) drag = null;
    if (click) press(p);
  };
  canvas.addEventListener("pointerup", lift);
  canvas.addEventListener("pointercancel", lift);
  canvas.addEventListener("pointerleave", () => { snapAt = null; $("where").textContent = ""; redraw(); });
  canvas.addEventListener("wheel", e => { e.preventDefault(); const p = at(e); zoom(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0015) * (e.ctrlKey ? 4 : 1)), p[0], p[1]); }, { passive: false });
  canvas.addEventListener("dblclick", () => mode === "pick" && fit());
  const near = p => { const [x, y] = toWorld(...p); return { x, y, r: 9 / view.s }; };
  async function snap(p) { return engine.json("snap", near(p)).catch(() => null); }
  function hover(p) {
    if (!doc.report) return;
    const [x, y] = toWorld(...p), k = doc.report.check.unit_mm;
    $("where").textContent = num(x * k) + ", " + num(y * k);
    if (mode === "pick") return;
    wanted = p;
    if (asking) return;
    asking = true;
    (async () => { while (wanted) { const q = wanted; wanted = null; const s = await snap(q); snapAt = s || (([x, y]) => ({ x, y, kind: "" }))(toWorld(...q)); redraw(); } asking = false; })();
  }
  async function press(p) {
    canvas.focus({ preventScroll: true });
    if (!doc.report || tab === "sheet") return;
    if (mode === "pick") return pick(p);
    const s = await snap(p) || (([x, y]) => ({ x, y, kind: "" }))(toWorld(...p));
    const k = doc.report.check.unit_mm;
    if (mode === "measure") {
      if (pts.length > 1) pts = [];
      pts.push(s);
      if (pts.length === 1) say(s.r && s.kind === "centre" ? `Circle or arc of radius ${len(s.r * k)}. Click a second place for a distance.` : "Click the second place.");
      else { const [dx, dy] = [(pts[1].x - pts[0].x) * k, (pts[1].y - pts[0].y) * k]; say(`${len(Math.hypot(dx, dy))}. Across ${len(Math.abs(dx))}, up ${len(Math.abs(dy))}.`); }
    } else {
      const round = pts.length === 0 && s.r > 0 && s.kind !== "end" && s.kind !== "middle";
      if (pts.length === 1 && pts[0].round || pts.length === 2) {
        const [x, y] = toWorld(...p), a = pts[0], b = pts[1];
        await change("dimension", a.round ? { x1: a.x, y1: a.y, r: a.r, x3: x, y3: y } : { x1: a.x, y1: a.y, x2: b.x, y2: b.y, x3: x, y3: y });
        pts = []; say("Click two places, or a circle.");
      } else if (round) {
        pts = [{ x: s.cx, y: s.cy, r: s.r, round: true }]; say("Click where the dimension goes.");
      } else { pts.push(s); say(pts.length === 1 ? "Click the second place." : "Click where the dimension goes."); }
    }
    redraw();
  }
  async function pick(p) {
    const buf = await engine.ask("pick", near(p)).catch(() => null);
    picked = null;
    if (!buf?.byteLength) { say(""); return redraw(); }
    const all = new Uint8Array(buf), z = all.indexOf(0), d = JSON.parse(text.decode(all.subarray(0, z)));
    picked = paths(buf, (z + 8) & ~7);
    const q = d.piece, one = { line: () => `Line, ${len(q.length)}`, circle: () => `Circle, diameter ${len(2 * q.radius)}`, arc: () => `Arc, radius ${len(q.radius)}, length ${len(q.length)}`, ellipse: () => `Ellipse, ${num(q.width)} x ${len(q.height)}`, spline: () => `Curve, ${len(q.length)}` }[q.kind]();
    const run = d.pieces > 1 ? ` ${d.closed ? d.hole ? "Hole" : "Outline" : "Open path"} of ${d.pieces} pieces, ${num(d.width)} x ${len(d.height)}, ${len(d.length)} long.` : "";
    say(`${one}.${run} Layer ${d.layer}. Delete takes it out.`);
    redraw();
  }

  // ---- asking for changes ----
  async function took(report) {
    doc.report = report; doc.inch = report.inch; picked = null;
    const c = report.check, g = paths(await engine.ask("geometry"));
    shape = g;
    report.extent = report.extent || null;
    show();
    if (tab === "sheet") sheet();
    if (tab === "print") await lay();
    tool.dispatchEvent(new CustomEvent("gnomon", { detail: { name: doc.name, ...c } }));
    if (parent !== window) parent.postMessage({ gnomon: "check", name: doc.name, sample: doc.sample, width: c.width, height: c.height, cut_length: c.cut_length, pierces: c.pierces, parts: c.parts, area: c.area, sound: !c.findings.some(f => f.level === "problem") }, "*");
  }
  async function change(op, data, done) {
    const stop = busy("Working on it");
    try { const r = await engine.json(op, data); doc.changed = true; await took(r); if (done) say(done); return r; }
    catch (e) { await trouble(e); }
    finally { stop(); }
  }
  async function trouble(e) {
    if (e.stopped) return;
    if (e.lost && doc.bytes) { say(e.message + " The drawing is back as it was opened."); return open(doc.name, doc.bytes, doc.sample, true); }
    say(e.message);
  }
  function busy(what) {
    const t = setTimeout(() => {
      $("blank").hidden = false;
      $("blank").replaceChildren(make("p", { textContent: what + "…" }), make("button", { type: "button", className: "gn-btn", textContent: "Stop", onclick: () => { engine.stop(); $("blank").hidden = true; if (doc.bytes) open(doc.name, doc.bytes, doc.sample, true).then(() => say("Stopped. The drawing is back as it was opened.")); } }));
    }, 500);
    return () => { clearTimeout(t); $("blank").hidden = true; };
  }
  const settings = () => engine.json("settings", { unit: doc.unit, inch: doc.inch ? 1 : 0, gap: doc.gap, role: Object.entries(doc.roles).map(([n, r]) => n + "\t" + r) });
  async function reset() { try { const r = await settings(); await took(r); } catch (e) { trouble(e); } }

  async function open(name, bytes, sample = false, again = false) {
    const stop = busy("Reading " + name);
    let r;
    try { r = await engine.json("open", bytes); }
    catch (e) {
      stop();
      if (e.stopped) return;
      // The drawing that was open is still there; the message says which file didn't open.
      $("blank").hidden = false;
      $("blank").replaceChildren(make("strong", { textContent: name + " didn’t open" }), make("p", { textContent: e.message }), make("button", { type: "button", className: "gn-btn", textContent: "Close", onclick() { $("blank").hidden = true; canvas.focus(); } }));
      return;
    }
    stop();
    Object.assign(doc, { name, bytes, sample, changed: false, unit: 0, gap: 2, roles: {} });
    shown = { kind: "", i: 0 }; pts = []; tiles = [];
    if (!again) say("");
    $("title").value = sample ? name.replace(".dxf", "").replace("-", " ").replace(/^./, c => c.toUpperCase()) : name.replace(/\.dxf$/i, "");
    $("unit").value = "0"; $("save-unit").value = r.inch ? "1" : "4";
    if (sample && keep("inch") && prefersInch() !== r.inch) { doc.inch = prefersInch(); $("save-unit").value = doc.inch ? "1" : "4"; r = await settings(); }
    await took(r);
    fit();
  }
  const prefersInch = () => { const s = keep("inch"); return s ? s === "1" : /^en-US/i.test(navigator.language || ""); };
  function keep(k, v) { try { if (v === undefined) return localStorage.getItem("gnomon." + k); localStorage.setItem("gnomon." + k, v); } catch { return null; } }

  // ---- the panel ----
  function show() {
    const r = doc.report, c = r.check, any = c.width > 0 || c.height > 0;
    $("name").replaceChildren(doc.sample ? "Sample part" : doc.name); $("name").title = doc.name;
    $("undo").disabled = !r.undo; $("redo").disabled = !r.redo; $("save").disabled = !r.entities;
    $("size").textContent = any ? `${num(c.width)} x ${len(c.height)}` : "Nothing drawn";
    for (const b of $("units").children) { const on = (b.dataset.inch === "1") === doc.inch; b.setAttribute("aria-checked", on); b.tabIndex = on ? 0 : -1; }
    const holes = c.hole_sizes.length ? c.hole_sizes.map(([d, n]) => `${n} at ${num(d)}`).join(", ") : "";
    facts($("facts"), [["Cut length", len(c.cut_length)], ["Pierces", c.pierces], ["Outlines", c.parts], ["Holes", c.holes ? c.holes + (holes ? ` (${holes})` : "") : 0], ["Area", area(c.area)]]);
    findings(); fixes(); layers(); cost(); examples();
    $("width").value = any ? num(c.width) : "";
    // One filled button: open while the sample shows, then repair while it's needed, then save.
    const mend = !$("repair").hidden && c.findings.some(f => f.level === "problem" && FIX[f.kind]);
    $("open").classList.toggle("primary", doc.sample); $("fix").classList.toggle("primary", !doc.sample && mend); $("save").classList.toggle("primary", !doc.sample && !mend);
    $("new").checked = doc.sample && !doc.changed;
  }
  const facts = (dl, rows) => dl.replaceChildren(...rows.map(([k, v]) => make("div", {}, make("dt", { textContent: k }), make("dd", { textContent: v }))));
  const WORD = { problem: "Problem", look: "Worth a look", note: "Note" };
  function findings() {
    const c = doc.report.check, list = c.findings.map(f => ({ ...f }));
    if (doc.report.mended_count) list.push({ kind: "mended", level: "look", title: `${many(doc.report.mended_count, "damaged line")} mended`, why: "Line " + doc.report.mended.slice(0, 4).map(m => m[0] + ": " + m[1]).join(" Line ") + (doc.report.mended_count > 4 ? " And more." : ""), at: [] });
    if (doc.report.skipped.length) list.push({ kind: "skipped", level: "note", title: "Not understood: " + doc.report.skipped.map(([k, n]) => n + " " + k).join(", "), why: "These records are left out of the check, and of a repaired file.", at: [] });
    const rows = list.map(f => {
      const go = f.at.length > 0, on = go && shown.kind === f.kind;
      const e = make(go ? "button" : "div", { className: "gn-finding" }, make("span", { className: "gn-level", textContent: WORD[f.level] + (on && f.at.length > 1 ? `, ${shown.i + 1} of ${f.at.length}` : "") }), make("strong", { textContent: f.title }), make("span", { className: "gn-why", textContent: f.why }));
      e.dataset.level = f.level; e.dataset.kind = f.kind;
      if (go) { e.type = "button"; e.title = f.at.length > 1 ? "Show the next place" : "Show the place"; if (on) e.setAttribute("aria-current", "true"); e.onclick = () => { shown = { kind: f.kind, i: on ? (shown.i + 1) % f.at.length : 0 }; goTo(f.at[shown.i]); findings(); $("findings").querySelector(`[data-kind="${f.kind}"]`).focus({ preventScroll: true }); }; }
      return e;
    });
    if (c.pierces && !c.findings.some(f => f.level === "problem")) rows.unshift(make("div", { className: "gn-finding" }, make("strong", { textContent: "Nothing here stops it being cut" })));
    $("findings").replaceChildren(...rows);
  }
  // What can be put right, by the finding it answers.
  const FIX = {
    gap: { key: "gaps", label: n => "Close gaps up to", field: "gap" },
    loose: { key: "join", label: () => "Join the ends", on: true },
    duplicate: { key: "doubles", label: () => "Take out lines that lie on others" },
    overlap: { key: "doubles", label: () => "Take out lines that lie on others" },
    speck: { key: "specks", label: f => "Take out " + many(f.count, "speck") },
    facets: { key: "rounds", label: f => f.count === 1 ? "Make the circle round again" : "Make the circles round again" },
    text: { key: "letters", label: () => "Turn the text into lines" },
    frame: { key: "frame", label: () => "Take out the rectangle round the parts" },
    units: { key: "state", label: () => "State the units as", field: "unit" },
  };
  function fixes() {
    const r = doc.report, was = {}, rows = new Map();
    $("fixes").querySelectorAll("input[type=checkbox]").forEach(i => { was[i.name] = i.checked; });
    const add = (key, label, on, field) => { if (!rows.has(key)) rows.set(key, make("label", { className: "gn-check" }, make("input", { type: "checkbox", name: key, checked: was[key] ?? on }), " " + label, ...(field ? [" ", field] : []))); };
    for (const f of r.check.findings) {
      const x = FIX[f.kind];
      if (!x) continue;
      let field = null;
      if (x.field === "gap") { field = make("input", { className: "gn-small", value: num(doc.gap), inputMode: "decimal", ariaLabel: "Largest gap to close, " + u() }); field.onchange = () => { const v = typed(field.value); if (v !== null && v >= 0) { doc.gap = toMm(v); reset(); } else field.value = num(doc.gap); }; field = make("span", {}, field, " " + u()); }
      if (x.field === "unit") { field = make("select", { ariaLabel: "Units" }, ...[["1", "millimetres"], ["25.4", "inches"], ["10", "centimetres"], ["1000", "metres"]].map(([value, t]) => new Option(t, value, false, +value === r.check.unit_mm))); field.onchange = () => { doc.unit = +field.value; reset(); }; }
      add(x.key, x.label(f), x.on ?? f.level !== "note", field);
    }
    if (doc.gap === 0 && !rows.has("gaps")) doc.gap = 2;
    const needed = rows.size > 0;
    if (r.loose > r.check.pierces && r.check.pierces) add("join", `Join ${many(r.loose, "piece")} into ${many(r.check.pierces, "path")}`, true);
    if (r.curves) add("arcs", `Turn ${many(r.curves, "free curve")} into arcs`, false);
    $("fixes").replaceChildren(...rows.values());
    $("repair").hidden = $("foot").hidden = !rows.size || !r.check.pierces;
    $("fix").textContent = needed ? "Repair" : "Tidy up";
  }
  $("repair").addEventListener("submit", async e => {
    e.preventDefault();
    const on = {}; $("fixes").querySelectorAll("input[type=checkbox]").forEach(i => { if (i.checked) on[i.name] = 1; });
    if (!Object.keys(on).length) return say("Nothing is ticked.");
    const before = doc.report.check;
    const r = await change("repair", on);
    if (!r) return;
    doc.unit = 0; shown = { kind: "", i: 0 };
    const left = r.check.findings.filter(f => f.level === "problem").length, gone = before.findings.filter(f => f.level !== "note").length - r.check.findings.filter(f => f.level !== "note").length;
    const saved = before.cut_length_as_drawn - r.check.cut_length;
    say(`Repaired${gone > 0 ? ` ${many(gone, "fault")}` : ""}.${saved > 0.01 ? ` ${len(saved)} less to cut.` : ""}${left ? ` ${many(left, "problem")} left.` : ""}`);
    fit();
  });
  function layers() {
    $("layer-unit").textContent = u();
    $("layers").replaceChildren(...doc.report.check.layers.map(l => {
      const s = make("select", { ariaLabel: "Used for, layer " + l.name }, ...[["cut", "Cut"], ["mark", "Mark or bend"], ["note", "Ignore"]].map(([v, t]) => new Option(t, v, false, v === l.role)));
      s.onchange = () => { doc.roles[l.name] = s.value; reset(); };
      return make("tr", {}, make("td", { textContent: l.name, title: l.name }), make("td", { className: "num", textContent: num(l.length) }), make("td", {}, s));
    }));
  }

  // ---- drawing ----
  const SHAPES = {
    plate: ["Plate", [["w", "Width", 100, 4], ["h", "Height", 60, 2.5], ["r", "Corner radius", 6, 0.25], ["d", "Corner holes", 6, 0.25], ["e", "Holes from the edges", 10, 0.375], ["c", "Centre hole", 0, 0]], v => [`RECTANG F ${v.r} ${v.x},${v.y} ${v.x + v.w},${v.y + v.h}`, ...(v.d > 0 ? [[v.e, v.e], [v.w - v.e, v.e], [v.e, v.h - v.e], [v.w - v.e, v.h - v.e]].map(([x, y]) => `CIRCLE ${v.x + x},${v.y + y} D ${v.d}`) : []), ...(v.c > 0 ? [`CIRCLE ${v.x + v.w / 2},${v.y + v.h / 2} D ${v.c}`] : [])]],
    flange: ["Flange or washer", [["o", "Outside diameter", 100, 4], ["b", "Bore", 40, 1.5], ["n", "Bolt holes", 6, 6, true], ["p", "Bolt circle", 75, 3], ["d", "Hole diameter", 9, 0.375]], v => [`CIRCLE ${v.x},${v.y} D ${v.o}`, ...(v.b > 0 ? [`CIRCLE ${v.x},${v.y} D ${v.b}`] : []), ...(v.d > 0 ? Array.from({ length: Math.min(Math.round(v.n), 360) }, (_, i) => { const a = Math.PI / 2 + 2 * Math.PI * i / Math.round(v.n); return `CIRCLE ${+(v.x + v.p / 2 * Math.cos(a)).toFixed(9)},${+(v.y + v.p / 2 * Math.sin(a)).toFixed(9)} D ${v.d}`; }) : [])]],
    gusset: ["Gusset", [["w", "Width", 80, 3], ["h", "Height", 80, 3], ["t", "Flat ends", 10, 0.375], ["r", "Corner cut", 8, 0.25]], v => [`PLINE ${v.x + v.r},${v.y} ${v.x + v.w},${v.y} ${v.x + v.w},${v.y + v.t} ${v.x + v.t},${v.y + v.h} ${v.x},${v.y + v.h} ${v.x},${v.y + v.r} C`]],
    slot: ["Slot", [["l", "Length", 40, 1.5], ["w", "Width", 8, 0.25]], v => [`PLINE ${v.x + v.w / 2},${v.y} ${v.x + v.l - v.w / 2},${v.y} A ${v.x + v.l - v.w / 2},${v.y + v.w} L ${v.x + v.w / 2},${v.y + v.w} A CL`]],
    hole: ["Hole", [["d", "Diameter", 6, 0.25]], v => [`CIRCLE ${v.x},${v.y} D ${v.d}`]],
    box: ["Rectangle", [["w", "Width", 40, 1.5], ["h", "Height", 20, 0.75], ["r", "Corner radius", 0, 0]], v => [`RECTANG F ${v.r} ${v.x},${v.y} ${v.x + v.w},${v.y + v.h}`]],
  };
  $("shape").append(...Object.entries(SHAPES).map(([k, s]) => new Option(s[0], k)));
  function fields() {
    const s = SHAPES[$("shape").value];
    $("shape-fields").replaceChildren(...[...s[1], ["x", $("shape").value === "flange" || $("shape").value === "hole" ? "Centre, across" : "Left edge at", 0, 0], ["y", $("shape").value === "flange" || $("shape").value === "hole" ? "Centre, up" : "Bottom edge at", 0, 0]].map(([k, label, mm, inch, count]) => {
      const i = make("input", { id: "gn-s-" + k, value: doc.inch ? inch : mm, inputMode: count ? "numeric" : "decimal", autocomplete: "off" }); i.dataset.k = k; if (count) i.dataset.count = 1;
      const l = make("label", { className: "gn-row" }, make("span", { textContent: label }), make("span", { className: "gn-unit" }, i, make("i", { textContent: count ? "" : u() })));
      return l;
    }));
  }
  $("shape").onchange = fields;
  $("make").addEventListener("submit", async e => {
    e.preventDefault();
    const fresh = $("new").checked, k = fresh ? 1 : (doc.inch ? IN : 1) / doc.report.check.unit_mm, v = {};
    for (const i of $("shape-fields").querySelectorAll("input")) {
      const n = typed(i.value || "0");
      i.toggleAttribute("aria-invalid", n === null || n < 0 && !"xy".includes(i.dataset.k));
      if (i.hasAttribute("aria-invalid")) { i.focus(); return say("That size needs a number."); }
      v[i.dataset.k] = i.dataset.count ? n : +(n * k).toFixed(9);
    }
    if (fresh) { try { const r = await engine.json("fresh", { inch: doc.inch ? 1 : 0 }); const name = SHAPES[$("shape").value][0].toLowerCase().replace(/ or.*/, "") + ".dxf"; Object.assign(doc, { name, bytes: null, sample: false, changed: false, unit: 0, gap: 2, roles: {}, report: r }); $("title").value = name.replace(".dxf", ""); $("save-unit").value = doc.inch ? "1" : "4"; } catch (x) { return trouble(x); } }
    if (await change("command", SHAPES[$("shape").value][2](v).join("\n"))) { $("new").checked = false; fit(); }
  });
  const history = []; let back = 0;
  $("command").addEventListener("submit", async e => {
    e.preventDefault();
    const line = $("line").value.trim();
    if (!line) return;
    history.push(line); back = history.length;
    const row = make("li", {}, make("code", { textContent: line }));
    $("log").hidden = false; $("log").append(row);
    const stop = busy("Drawing");
    try { const empty = !doc.report.entities, r = await engine.json("command", line + "\n\n"); doc.changed = true; for (const l of r.log) row.append(make("span", { textContent: l })); await took(r); if (empty) fit(); $("line").value = ""; }
    catch (x) { row.append(make("span", { className: "gn-bad", textContent: x.message.replace(/^line \d+: /, "") })); if (x.lost) trouble(x); }
    finally { stop(); }
    $("log").scrollTop = $("log").scrollHeight;
  });
  $("line").addEventListener("keydown", e => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    back = Math.max(0, Math.min(history.length, back + (e.key === "ArrowUp" ? -1 : 1))); $("line").value = history[back] || ""; e.preventDefault();
  });
  const EXAMPLES = [["CIRCLE 50,30 8", "a hole at 50,30 with radius 8"], ["RECTANG 0,0 100,60", "a rectangle by its corners"], ["MOVE L  0,0 0,20", "move the last thing up 20"], ["COPY L  0,0 30,0", "copy it 30 to the right"], ["ROTATE L  0,0 45", "turn it 45° about 0,0"], ["-LAYER M MARK", "draw on layer MARK from here on"]];
  function examples() {
    if ($("examples").childElementCount) return;
    $("examples").replaceChildren(...EXAMPLES.map(([c, what]) => make("button", { type: "button", onclick() { $("line").value = c; $("line").focus(); } }, make("code", { textContent: c }), make("span", { textContent: what }))));
  }

  // ---- the sheet, the template ----
  const PAPERS = [["A4", 297, 210], ["A3", 420, 297], ["A2", 594, 420], ["Letter", 279.4, 215.9], ["Tabloid", 431.8, 279.4], ["Arch C", 609.6, 457.2]];
  for (const id of ["paper", "tile-paper"]) $(id).append(...PAPERS.map(p => new Option(p[0], p[0])));
  const paper = id => { const p = PAPERS.find(p => p[0] === $(id).value); return { w: p[1], h: p[2] }; };
  const sheetArgs = as => {
    const c = doc.report.check, cell = [];
    if ($("material").value.trim()) cell.push("Material\t" + $("material").value.trim());
    if ($("qty").value.trim()) cell.push("Quantity\t" + $("qty").value.trim());
    cell.push("Cut length\t" + len(c.cut_length), "Pierces\t" + c.pierces);
    return { as, ...paper("paper"), title: $("title").value.trim() || "Part", dims: $("dims").checked ? 1 : 0, cell };
  };
  let sheetUrl = "", sheetTurn = 0;
  async function sheet() {
    const turn = ++sheetTurn;
    try {
      const svg = await engine.ask("sheet", sheetArgs("svg"));
      if (turn !== sheetTurn) return;
      URL.revokeObjectURL(sheetUrl);
      $("sheet").src = sheetUrl = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
      $("sheet").hidden = tab !== "sheet"; $("sheet-pdf").disabled = $("sheet-dxf").disabled = false;
    } catch (e) { $("sheet").hidden = true; $("sheet-pdf").disabled = $("sheet-dxf").disabled = true; trouble(e); }
  }
  $("sheet-form").addEventListener("input", () => { clearTimeout(sheet.t); sheet.t = setTimeout(sheet, 150); });
  $("sheet-form").addEventListener("submit", e => e.preventDefault());
  async function lay() {
    tiles = await engine.json("tiles", paper("tile-paper")).catch(() => []);
    const n = +text.decode(await engine.ask("template", { as: "count", ...paper("tile-paper") }).catch(() => bytesOf.encode("0")));
    $("tile-count").textContent = n === 1 ? "The part fits on one sheet at full size." : n ? `${n} sheets at full size, overlapping by 10 mm, with lines to trim and join by.` : "";
    $("tile-pdf").disabled = !n || n > 400;
    fit();
  }
  $("tile-paper").onchange = lay;

  // ---- cost ----
  const rates = () => Object.fromEntries([...$("cost").querySelectorAll("[data-rate]")].map(i => [i.dataset.rate, typed(i.value)]));
  // The rates are typed in one system of units; they are changed over when the drawing's is another.
  let rateInch = null;
  function cost() {
    if (rateInch !== null && rateInch !== doc.inch) for (const [k, f] of [["speed", 1 / IN], ["stock", 0.09290304]]) { const v = typed($("c-" + k).value); if (v) $("c-" + k).value = +(doc.inch ? v * f : v / f).toPrecision(4); }
    rateInch = doc.inch;
    const c = doc.report?.check, r = rates();
    for (const e of $("cost").querySelectorAll("[data-u]")) e.textContent = { speed: u() + "/min", area: doc.inch ? "ft²" : "m²" }[e.dataset.u];
    if (!c) return;
    const out = [], secs = r.speed > 0 ? c.cut_length / toMm(r.speed) * 60 + c.pierces * (r.pierce || 0) : null;
    const clock = s => s < 60 ? Math.round(s) + " s" : Math.floor(Math.round(s) / 60) + " min " + Math.round(s) % 60 + " s";
    const stock = r.stock > 0 ? c.width * c.height / (doc.inch ? 144 * IN * IN : 1e6) * r.stock : 0, qty = Math.max(1, r.qty || 1), cur = $("c-money").value.trim(), money = v => (cur.length > 1 && /\w$/.test(cur) ? cur + " " : cur) + v.toFixed(2);
    if (secs !== null) out.push(["Cutting time, each", clock(secs)]);
    if (secs !== null && r.hour > 0 || stock) { const each = (secs !== null && r.hour > 0 ? secs / 3600 * r.hour : 0) + stock; out.push(["Each", money(each)], [`Order of ${qty}`, money(each * qty + (r.setup || 0))]); }
    const mail = $("c-mail").value.trim(), order = quoting && /^[^\s@?&]+@[^\s@?&]+\.[^\s@?&]+$/.test(mail) && c.pierces && !doc.sample;
    $("order").hidden = !order;
    if (order) $("order-mail").href = `mailto:${mail}?subject=${encodeURIComponent("Order: " + doc.name)}&body=${encodeURIComponent([`Part: ${doc.name} (attached)`, `Size: ${num(c.width)} x ${len(c.height)}`, ...out.map(([k, v]) => k + ": " + v), "", "Material: ", "Deliver to: ", ""].join("\n"))}`;
    facts($("cost-out"), out.length ? out : [["Cut length", len(c.cut_length)], ["Pierces", c.pierces]]);
  }
  let quoting = false;
  const words = () => ({ money: $("c-money").value.trim(), mail: $("c-mail").value.trim() });
  const typedRate = () => { if (!quoting) keep("rates", JSON.stringify({ ...rates(), ...words(), inch: doc.inch ? "1" : "0" })); cost(); };
  $("cost").addEventListener("input", typedRate); $("c-mail").addEventListener("input", typedRate);
  $("cost").addEventListener("submit", e => e.preventDefault());
  $("cost-link").onclick = () => {
    copy(new URL("./", base).href + rateHash(), "Copied. The link opens this page with these rates.");
  };
  $("cost-code").onclick = () => copy(`<iframe src="${new URL("embed/", base).href + rateHash().replace(/&/g, "&amp;")}" width="100%" height="720" style="border:0" title="Check and price a DXF"></iframe>`, "Copied. Paste it into your page. Your customers see the price, not the rates.");
  const rateHash = () => "#cost&" + Object.entries({ ...rates(), ...words(), qty: "", inch: doc.inch ? "1" : "0" }).filter(([, v]) => v).map(([k, v]) => k + "=" + encodeURIComponent(v)).join("&");
  async function copy(t, done) { try { await navigator.clipboard.writeText(t); say(done); } catch { say(t); } }
  function setRates(r) { $("c-money").value = String(r.money || "").slice(0, 4); $("c-mail").value = r.mail || ""; for (const i of $("cost").querySelectorAll("[data-rate]")) if (r[i.dataset.rate] != null && r[i.dataset.rate] !== "") i.value = r[i.dataset.rate]; }

  // ---- saving ----
  function hand(name, data, type) {
    const a = make("a", { href: URL.createObjectURL(new Blob([data], { type })), download: name });
    document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(a.href), 60000);
    say(name + " is in your downloads.");
  }
  const stem = () => (doc.sample ? "sample-part" : doc.name.replace(/\.dxf$/i, "") || "drawing");
  async function save(op, args, name, type) { try { hand(name, await engine.ask(op, args), type); } catch (e) { trouble(e); } }
  $("save-file").onclick = () => {
    const f = $("format").value, svg = f === "svg";
    $("save-box").hidePopover?.();
    save("save", { as: svg ? "svg" : "dxf", version: svg ? "R2000" : f, code: $("save-unit").value }, stem() + (doc.changed && doc.bytes ? "-repaired" : "") + (svg ? ".svg" : ".dxf"), svg ? "image/svg+xml" : "application/dxf");
  };
  const saveHint = () => { const f = $("format").value; $("save-unit").disabled = f === "svg"; $("save-hint").textContent = f === "R12" ? `R12 has no place to state its units. Tell the shop they’re ${$("save-unit").value === "1" ? "inches" : "millimetres"}.` : f === "svg" ? "Lines at their true size." : ""; };
  $("format").onchange = $("save-unit").onchange = saveHint;
  $("sheet-pdf").onclick = () => save("sheet", sheetArgs("pdf"), stem() + "-sheet.pdf", "application/pdf");
  $("sheet-dxf").onclick = () => save("sheet", sheetArgs("dxf"), stem() + "-sheet.dxf", "application/dxf");
  $("tile-pdf").onclick = () => save("template", { ...paper("tile-paper"), title: stem() }, stem() + "-full-size.pdf", "application/pdf");

  // ---- a drawing in a link ----
  // #draw= holds commands, #dxf= a whole small file, packed. Neither is sent to the server.
  const through = async (stream, data) => new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(stream)).arrayBuffer());
  const LONGEST = 24000;
  $("link").onclick = async () => {
    try {
      const packed = await through(new CompressionStream("deflate-raw"), await engine.ask("save", { as: "dxf", version: "R2000", code: $("save-unit").value }));
      let s = ""; for (let i = 0; i < packed.length; i += 8192) s += String.fromCharCode(...packed.subarray(i, i + 8192));
      const code = btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
      if (code.length > LONGEST) return $("link-hint").textContent = "This drawing is too big for a link. Save the file and send that.";
      $("save-box").hidePopover?.();
      copy(new URL("./", base).href + "#name=" + encodeURIComponent(stem()) + "&dxf=" + code, "Copied. Whoever opens the link sees this drawing.");
    } catch (e) { trouble(e); }
  };
  async function fromLink(hash) {
    const name = (hash.get("name") || (hash.has("draw") ? "part" : "drawing")).slice(0, 80) + ".dxf";
    if (hash.has("dxf")) {
      const raw = Uint8Array.from(atob(hash.get("dxf").replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0));
      return open(name, await through(new DecompressionStream("deflate-raw"), raw));
    }
    const inch = /^in/i.test(hash.get("unit") || "");
    await engine.json("fresh", { inch: inch ? 1 : 0 });
    const lines = hash.get("draw").split(/[;\n]/).map(l => l.trim()).filter(Boolean);
    let wrong = "";
    for (const l of lines) { try { await engine.json("command", l + "\n\n"); } catch (e) { wrong ||= `${l}: ${e.message.replace(/^line \d+: /, "")}`; } }
    // Kept as a file, so that Undo and Stop have something to go back to.
    const made = new Uint8Array(await engine.ask("save", { as: "dxf", version: "R2000", code: inch ? 1 : 4 }));
    await open(name, made);
    if (wrong) say("One line of the link didn’t work. " + wrong);
  }

  // ---- the bar ----
  $("open").onclick = () => $("file").click();
  const take = async f => { if (f) open(f.name, new Uint8Array(await f.arrayBuffer())); };
  $("file").onchange = () => { take($("file").files[0]); $("file").value = ""; };
  $("undo").onclick = async () => { await change("undo"); }; $("redo").onclick = async () => { await change("redo"); };
  $("fit").onclick = fit;
  // Rows of choices move with the arrow keys.
  function group(el, choose) {
    el.addEventListener("click", e => { const b = e.target.closest("button"); if (b) choose(b); });
    el.addEventListener("keydown", e => { const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]; if (!d) return; const all = [...el.children], b = all[(all.indexOf(document.activeElement) + d + all.length) % all.length]; e.preventDefault(); b.focus(); choose(b); });
  }
  function setMode(m) {
    mode = m; pts = []; snapAt = null; picked = null;
    for (const b of $("modes").children) { const on = b.dataset.mode === m; b.setAttribute("aria-checked", on); b.tabIndex = on ? 0 : -1; }
    canvas.dataset.mode = m;
    say({ pick: "", measure: "Click two places.", dimension: "Click two places, or a circle." }[m]); redraw();
  }
  group($("modes"), b => { if (tab === "sheet") setTab("check"); setMode(b.dataset.mode); });
  group($("units"), b => { doc.inch = b.dataset.inch === "1"; keep("inch", doc.inch ? "1" : "0"); $("save-unit").value = doc.inch ? "1" : "4"; saveHint(); reset().then(fields); });
  function setTab(t) {
    tab = t; if (t !== "check" && mode !== "pick") setMode("pick");
    for (const b of $("tabs").children) { const on = b.id === "gn-t-" + t; b.setAttribute("aria-selected", on); b.tabIndex = on ? 0 : -1; $("p-" + b.id.slice(5)).hidden = !on; }
    $("sheet").hidden = t !== "sheet" || !sheetUrl; canvas.hidden = t === "sheet";
    if (t === "sheet" && doc.report) sheet();
    if (t === "print" && doc.report) lay(); else fit();
  }
  group($("tabs"), b => setTab(b.id.slice(5)));
  $("unit").onchange = () => { doc.unit = +$("unit").value; reset().then(fit); };
  $("resize").addEventListener("submit", async e => { e.preventDefault(); const v = typed($("width").value); if (!(v > 0)) return say("The width has to be more than zero."); if (await change("resize", { width: toMm(v) }, `Scaled to ${v} ${u()} wide.`)) fit(); });
  addEventListener("keydown", e => {
    const typing = /^(INPUT|SELECT|TEXTAREA)$/.test(document.activeElement?.tagName);
    if (e.key === "Escape") { if (pts.length || picked) { pts = []; picked = null; say(""); redraw(); } else if (mode !== "pick" && !typing) setMode("pick"); return; }
    if (typing) return;
    const z = (e.ctrlKey || e.metaKey) && e.key.toLowerCase();
    if (z === "z" && !e.shiftKey && !$("undo").disabled) { e.preventDefault(); $("undo").click(); return; }
    if ((z === "y" || z === "z" && e.shiftKey) && !$("redo").disabled) { e.preventDefault(); $("redo").click(); return; }
    if (document.activeElement !== canvas || e.ctrlKey || e.metaKey) return;
    const step = 60 / view.s, moves = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key];
    if (moves) { view.x += moves[0]; view.y += moves[1]; redraw(); e.preventDefault(); }
    else if (e.key === "+" || e.key === "=") zoom(1.3); else if (e.key === "-") zoom(1 / 1.3); else if (e.key === "0") fit();
    else if ((e.key === "Delete" || e.key === "Backspace") && picked) { e.preventDefault(); change("erase", "", "Taken out. Undo puts it back."); }
  });

  // ---- dropping a file ----
  let depth = 0;
  const files = e => [...(e.dataTransfer?.types || [])].includes("Files");
  addEventListener("dragenter", e => { if (files(e)) { depth++; $("drop").hidden = false; } });
  addEventListener("dragleave", e => { if (files(e) && --depth <= 0) { depth = 0; $("drop").hidden = true; } });
  addEventListener("dragover", e => { if (files(e)) e.preventDefault(); });
  addEventListener("drop", e => { if (!files(e)) return; e.preventDefault(); depth = 0; $("drop").hidden = true; take(e.dataTransfer.files[0]); });
  addEventListener("paste", e => { const f = e.clipboardData?.files[0]; if (f) take(f); });
  // A page that frames this one can hand it a drawing.
  addEventListener("message", e => { if (e.source === parent && e.data?.gnomon === "open" && e.data.bytes) open(String(e.data.name || "drawing.dxf"), new Uint8Array(e.data.bytes)); });

  // ---- start ----
  (async () => {
    const hash = new URLSearchParams(location.hash.slice(1)), first = tool.dataset.tab || "";
    let r = {}; try { r = JSON.parse(keep("rates") || "{}"); } catch { /* start blank */ }
    const linked = Object.fromEntries(hash);
    setRates(r); if (r.inch) rateInch = r.inch === "1";
    if (hash.has("cost")) { for (const i of $("cost").querySelectorAll("[data-rate]")) if (i.dataset.rate !== "qty") i.value = ""; setRates(linked); if (linked.inch) rateInch = linked.inch === "1"; }
    // In someone's own page the rates are theirs: the visitor sees the price and the quantity.
    if (hash.has("cost") && document.body.classList.contains("gn-embed")) {
      quoting = true; $("cost-shop").hidden = true;
      for (const r of $("cost").children) if (!r.querySelector("#gn-c-qty")) r.hidden = true;
    }
    const pap = /^en-(US|CA)|^es-MX/i.test(navigator.language || "") ? "Letter" : "A4";
    $("paper").value = $("tile-paper").value = pap;
    doc.inch = prefersInch(); fields();
    const sample = tool.dataset.sample || "motor-plate";
    let note = "";
    if (hash.get("dxf") || hash.get("draw")) try { await fromLink(hash); fields(); } catch { note = "The drawing in this link is damaged. It may have been cut short."; }
    if (!doc.report) try {
      const bytes = own.sample ? own.sample[sample] : new Uint8Array(await (await fetch(own.samples + sample + ".dxf")).arrayBuffer());
      await open(sample + ".dxf", bytes, true);
      fields(); if (note) say(note);
    } catch (e) { say(e.message); }
    {
      const t = hash.has("cost") ? "cost" : ["check", "layers", "draw", "sheet", "print", "cost"].find(t => hash.get(t) === "") || hash.get("tab") || first;
      if ($("t-" + t) && t !== "check" && doc.report) setTab(t);
    }
    addEventListener("hashchange", () => location.reload());
  })();
})();
