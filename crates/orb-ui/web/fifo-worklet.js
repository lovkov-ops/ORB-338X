// The web app's sound output (crates/orb-ui/src/web.rs): a FIFO in the browser's audio thread.
// The engine runs on the page's main thread; this processor asks it for frames whenever its
// buffer runs below `target` and plays what it has (silence when it runs dry).
class OrbFifo extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const o = options.processorOptions || {};
    this.cap = 16384;
    this.l = new Float32Array(this.cap);
    this.r = new Float32Array(this.cap);
    this.read = 0;
    this.size = 0;
    this.target = o.target || 3072;
    this.chunk = o.chunk || 1024;
    this.inflight = 0;
    this.port.onmessage = (e) => {
      const l = e.data.l;
      const r = e.data.r;
      this.inflight = Math.max(0, this.inflight - l.length);
      let w = (this.read + this.size) % this.cap;
      for (let i = 0; i < l.length && this.size < this.cap; i++) {
        this.l[w] = l[i];
        this.r[w] = r[i];
        w = (w + 1) % this.cap;
        this.size++;
      }
    };
    this.ask();
  }

  ask() {
    const want = this.target - this.size - this.inflight;
    if (want > 0) {
      const n = Math.ceil(want / this.chunk) * this.chunk;
      this.inflight += n;
      this.port.postMessage(n);
    }
  }

  process(inputs, outputs) {
    const out = outputs[0];
    const L = out[0];
    const R = out.length > 1 ? out[1] : null;
    for (let i = 0; i < L.length; i++) {
      let l = 0;
      let r = 0;
      if (this.size > 0) {
        l = this.l[this.read];
        r = this.r[this.read];
        this.read = (this.read + 1) % this.cap;
        this.size--;
      }
      L[i] = R ? l : 0.5 * (l + r);
      if (R) R[i] = r;
    }
    this.ask();
    return true;
  }
}

registerProcessor('orb-fifo', OrbFifo);
