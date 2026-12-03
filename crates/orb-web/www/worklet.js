// The engine in the audio thread (this fork's web app): the WebAssembly module of orb-web,
// compiled here from the bytes the page passes, renders each 128-frame quantum.
class OrbProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const module = new WebAssembly.Module(options.processorOptions.wasm);
    this.orb = new WebAssembly.Instance(module, {}).exports;
    this.port.onmessage = (e) => this.message(e.data);
  }

  message(m) {
    const orb = this.orb;
    if (m.type === 'load') {
      const bytes = new Uint8Array(m.song);
      const ptr = orb.orb_alloc(bytes.length);
      new Uint8Array(orb.memory.buffer, ptr, bytes.length).set(bytes);
      const t0 = Date.now();
      const r = orb.orb_load(ptr, bytes.length);
      this.port.postMessage({ type: 'loaded', ok: r === 0, ms: Date.now() - t0 });
    } else if (m.type === 'play') {
      orb.orb_play(m.on ? 1 : 0);
    }
  }

  process(inputs, outputs) {
    const out = outputs[0];
    const n = out[0].length;
    const orb = this.orb;
    orb.orb_render(n);
    const l = orb.orb_left();
    if (l !== 0) {
      // the memory may have grown: a new view each time
      const mem = orb.memory.buffer;
      out[0].set(new Float32Array(mem, l, n));
      if (out.length > 1) out[1].set(new Float32Array(mem, orb.orb_right(), n));
    }
    return true;
  }
}

registerProcessor('orb-processor', OrbProcessor);
