// gnomon in a worker: one request in, one answer out.
let wasm, src;
async function boot() {
  const r = src instanceof ArrayBuffer ? src : await fetch(src);
  const m = src instanceof ArrayBuffer ? await WebAssembly.instantiate(r, {}) : await WebAssembly.instantiateStreaming(r, {}).catch(async () => WebAssembly.instantiate(await (await fetch(src)).arrayBuffer(), {}));
  wasm = m.instance.exports;
}
let line = Promise.resolve();
onmessage = ({ data }) => {
  if (data.src) { src = data.src; line = boot(); return; }
  line = line.then(() => run(data), e => { postMessage({ id: data.id, ok: false, text: "gnomon didn’t load: " + e.message }); throw e; });
  line.catch(() => {});
};
async function run({ id, op, bytes }) {
  if (!wasm) await boot();
  try {
    const p = wasm.input(bytes.length);
    new Uint8Array(wasm.memory.buffer, p, bytes.length).set(bytes);
    const n = wasm.call(op), at = wasm.output();
    const out = wasm.memory.buffer.slice(at, at + Math.abs(n));
    if (n < 0) postMessage({ id, ok: false, text: new TextDecoder().decode(out) });
    else postMessage({ id, ok: true, out }, [out]);
  } catch (e) {
    // The program stopped where it stood; start again with an empty one.
    wasm = null;
    postMessage({ id, ok: false, lost: true, text: "gnomon stopped while working on this drawing." });
  }
}
