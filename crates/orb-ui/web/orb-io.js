// The web app's files (crates/orb-ui/src/web.rs): the app's disk kept in the browser's storage
// (IndexedDB), and files moved to and from the computer (a file picker, a download).
(function () {
  const DB = 'orb-338x';
  const STORE = 'files';
  const HANDLES = 'handles';
  let opened = null;

  function db() {
    if (!opened) {
      opened = new Promise((resolve, reject) => {
        const r = indexedDB.open(DB, 2);
        r.onupgradeneeded = () => {
          const names = r.result.objectStoreNames;
          if (!names.contains(STORE)) r.result.createObjectStore(STORE);
          // the computer folder the user chose (orbDisk), kept between visits
          if (!names.contains(HANDLES)) r.result.createObjectStore(HANDLES);
        };
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(r.error);
      });
    }
    return opened;
  }

  function write(fn) {
    db().then((d) => {
      const tx = d.transaction(STORE, 'readwrite');
      fn(tx.objectStore(STORE));
      tx.onerror = () => console.error('ORB-338X storage:', tx.error);
    }).catch((e) => console.error('ORB-338X storage:', e));
  }

  window.orbStore = {
    // every stored entry as [path, Uint8Array] (a file) or [path, null] (a folder)
    loadAll: async function () {
      try {
        const d = await db();
        return await new Promise((resolve, reject) => {
          const out = [];
          const req = d.transaction(STORE, 'readonly').objectStore(STORE).openCursor();
          req.onsuccess = () => {
            const c = req.result;
            if (c) {
              out.push([String(c.key), c.value]);
              c.continue();
            } else {
              resolve(out);
            }
          };
          req.onerror = () => reject(req.error);
        });
      } catch (e) {
        console.error('ORB-338X storage:', e);
        return [];
      }
    },
    put: function (path, bytes) { write((s) => s.put(bytes, path)); },
    mkdir: function (path) { write((s) => s.put(null, path)); },
    del: function (path) { write((s) => s.delete(path)); },
  };

  // The app's shortcuts that are also the browser's (Cmd/Ctrl + F find, G find next, L the
  // address bar, N a new window): the app keeps them. eframe already keeps O, S and P. A browser
  // that reserves one for itself (Chrome's Cmd+N) still takes it.
  window.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && !e.altKey && ['f', 'g', 'l', 'n'].includes(e.key.toLowerCase())) {
      e.preventDefault();
    }
  }, true);

  // ---- touch screens -----------------------------------------------------------------------
  // A finger comes to the page twice, as pointer events (pointerType "touch") and as touch
  // events, and eframe reads both: the app saw each tap twice (a menu opened and closed at
  // once). The app keeps the pointer events (a press and a release, run in the browser's user
  // gesture, which file pickers and downloads need) and the touch moves (a finger's drag); the
  // touch starts and ends no longer reach it. Only the first finger counts.
  // `orbTouch.active`: whether the last press was a finger's (web.rs: a long press is the right
  // button). `orbTouch.two`: two fingers are down, a scroll (web.rs drops the first finger's
  // press): their moves are the mouse wheel's, at the point between them.
  window.orbTouch = {
    active: false,
    two: false,
    isActive: () => window.orbTouch.active,
    isTwo: () => window.orbTouch.two,
  };
  const canvas = () => document.getElementById('orb');
  // the fingers' middle as they moved last, and where they came down: their scroll goes to what
  // is there (the arranger is a thin strip they soon leave)
  let between = null;
  let anchor = null;
  const middle = (t) => ({ x: (t[0].clientX + t[1].clientX) / 2, y: (t[0].clientY + t[1].clientY) / 2 });
  window.addEventListener('touchmove', (e) => {
    if (!window.orbTouch.two) return;
    e.stopPropagation();
    if (e.cancelable) e.preventDefault();
    if (e.touches.length < 2 || !between || !anchor) return;
    const m = middle(e.touches);
    const c = canvas();
    if (c) {
      const at = { clientX: anchor.x, clientY: anchor.y, bubbles: true };
      document.dispatchEvent(new MouseEvent('mousemove', at));
      c.dispatchEvent(new WheelEvent('wheel', {
        ...at, deltaX: between.x - m.x, deltaY: between.y - m.y, deltaMode: 0, cancelable: true,
      }));
    }
    between = m;
  }, { capture: true, passive: false });
  for (const type of ['touchstart', 'touchend', 'touchcancel']) {
    window.addEventListener(type, (e) => {
      if (e.target !== canvas()) return;
      e.stopPropagation();
      if (e.cancelable) e.preventDefault();
      if (type === 'touchstart' && e.touches.length >= 2) {
        window.orbTouch.two = true;
        between = middle(e.touches);
        if (e.touches.length === 2) anchor = between;
      } else if (type !== 'touchstart' && e.touches.length < 2) {
        between = null;
        // the two-finger mode ends with the last finger (after its release, which web.rs drops,
        // and the frame with their last scroll)
        if (e.touches.length === 0) setTimeout(() => { window.orbTouch.two = false; }, 100);
      }
      // iOS opens its keyboard only in a touch's own event: the app's text field again
      const a = document.activeElement;
      if (type === 'touchend' && a && a !== canvas() && /^(INPUT|TEXTAREA)$/.test(a.tagName)) {
        a.blur();
        a.focus();
      }
    }, { capture: true, passive: false });
  }
  for (const type of ['pointerdown', 'pointermove', 'pointerup', 'pointercancel']) {
    window.addEventListener(type, (e) => {
      if (type === 'pointerdown') window.orbTouch.active = e.pointerType === 'touch';
      if (e.pointerType !== 'touch') return;
      if (!e.isPrimary) {
        e.stopPropagation();
        return;
      }
      if (type === 'pointercancel') {
        // eframe has no pointercancel: the finger's release
        document.dispatchEvent(new PointerEvent('pointerup', {
          pointerId: e.pointerId, pointerType: 'touch', isPrimary: true, button: 0, buttons: 0,
          clientX: e.clientX, clientY: e.clientY, bubbles: true,
        }));
      }
      if (type === 'pointerup' || type === 'pointercancel') {
        // a lifted finger hovers nowhere (eframe's touch end did this)
        setTimeout(() => { const c = canvas(); if (c) c.dispatchEvent(new MouseEvent('mouseleave')); }, 0);
      }
    }, true);
  }

  // ---- a folder of the computer (Chrome, Edge: the File System Access API) ----------------
  // The app reads the folder's songs into its disk under /Computer/<name> (web.rs) and writes
  // each change back here, one at a time in order.
  const SONG = /\.(rbs|rbsx)$/i;
  let folder = null;
  let queue = Promise.resolve();

  function handles(mode) {
    return db().then((d) => d.transaction(HANDLES, mode).objectStore(HANDLES));
  }

  async function keepHandle(h) {
    const s = await handles('readwrite');
    await new Promise((resolve, reject) => {
      const r = s.put(h, 'songs');
      r.onsuccess = () => resolve();
      r.onerror = () => reject(r.error);
    });
  }

  async function keptHandle() {
    const s = await handles('readonly');
    return new Promise((resolve) => {
      const r = s.get('songs');
      r.onsuccess = () => resolve(r.result || null);
      r.onerror = () => resolve(null);
    });
  }

  // the songs and folders under `dir` as [relative path, Uint8Array | null]
  async function scan(dir, prefix, out, depth) {
    for await (const [name, h] of dir.entries()) {
      if (name.startsWith('.')) continue;
      const rel = prefix ? prefix + '/' + name : name;
      if (h.kind === 'directory') {
        out.push([rel, null]);
        if (depth < 6) await scan(h, rel, out, depth + 1);
      } else if (SONG.test(name)) {
        const f = await h.getFile();
        out.push([rel, new Uint8Array(await f.arrayBuffer())]);
      }
    }
    return out;
  }

  async function dirOf(rel, create) {
    let d = folder;
    const parts = rel.split('/').filter((p) => p);
    const name = parts.pop();
    for (const p of parts) d = await d.getDirectoryHandle(p, { create });
    return [d, name];
  }

  function enqueue(fn) {
    const p = queue.then(() => {
      if (!folder) throw new Error('no computer folder');
      return fn();
    });
    queue = p.catch(() => {});
    return p;
  }

  window.orbDisk = {
    supported: function () { return typeof window.showDirectoryPicker === 'function'; },
    // the folder the user picks: { name, entries }; null when cancelled
    choose: async function () {
      try {
        const h = await window.showDirectoryPicker({ id: 'orb-songs', mode: 'readwrite' });
        folder = h;
        await keepHandle(h).catch(() => {});
        return { name: h.name, entries: await scan(h, '', [], 0) };
      } catch (e) {
        if (e && e.name === 'AbortError') return null;
        throw e;
      }
    },
    // the folder of an earlier visit: { name, entries } when it may be read without asking,
    // { name, ask: true } when the browser must ask first, null when there is none
    restore: async function (ask) {
      try {
        const h = await keptHandle();
        if (!h || typeof h.queryPermission !== 'function') return null;
        let p = await h.queryPermission({ mode: 'readwrite' });
        if (p !== 'granted' && ask) p = await h.requestPermission({ mode: 'readwrite' });
        if (p !== 'granted') return { name: h.name, ask: true };
        folder = h;
        return { name: h.name, entries: await scan(h, '', [], 0) };
      } catch (e) {
        console.warn('ORB-338X folder:', e);
        return null;
      }
    },
    // the folder read again: [relative path, Uint8Array | null]
    rescan: function () { return enqueue(() => scan(folder, '', [], 0)); },
    write: function (rel, bytes) {
      return enqueue(async () => {
        const [d, name] = await dirOf(rel, true);
        const w = await (await d.getFileHandle(name, { create: true })).createWritable();
        await w.write(bytes);
        await w.close();
      });
    },
    remove: function (rel) {
      return enqueue(async () => {
        const [d, name] = await dirOf(rel, false);
        await d.removeEntry(name);
      });
    },
    mkdir: function (rel) {
      return enqueue(async () => {
        const [d, name] = await dirOf(rel, true);
        await d.getDirectoryHandle(name, { create: true });
      });
    },
  };

  window.orbFiles = {
    // the files the user picks, as [name, Uint8Array]; [] when the picker is cancelled
    // with `folder`, a whole folder: each name is its path in the folder ("Songs/a.rbs")
    pick: function (accept, multiple, folder) {
      // a phone's or a tablet's picker greys out files of extensions it does not know (iOS) or
      // ignores the filter (Android): there it lists every file, and the app skips the rest
      const phone = /iPad|iPhone|iPod|Android/.test(navigator.userAgent)
        || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
      return new Promise((resolve) => {
        const input = document.createElement('input');
        input.type = 'file';
        if (!phone) input.accept = accept;
        input.multiple = multiple;
        if (folder) input.webkitdirectory = true;
        input.style.display = 'none';
        document.body.appendChild(input);
        let done = false;
        const finish = async () => {
          if (done) return;
          done = true;
          const out = [];
          for (const f of Array.from(input.files || [])) {
            // of a folder only the songs are read
            if (folder && !/\.(rbs|rbsx)$/i.test(f.name)) continue;
            out.push([f.webkitRelativePath || f.name, new Uint8Array(await f.arrayBuffer())]);
          }
          input.remove();
          resolve(out);
        };
        input.addEventListener('change', finish);
        input.addEventListener('cancel', finish);
        input.click();
      });
    },
    // the browser's own Open dialog (Chrome, Edge): only songs, in the folder the Save dialog
    // used last (one id: the browser keeps it for this site); [[name, Uint8Array, handle]], []
    // when cancelled
    canOpen: function () { return typeof window.showOpenFilePicker === 'function'; },
    open: async function () {
      try {
        const [h] = await window.showOpenFilePicker({
          id: 'orb-save',
          types: [{ description: 'Songs (.rbs, .rbsx)', accept: { 'application/octet-stream': ['.rbs', '.rbsx'] } }],
          excludeAcceptAllOption: true,
          multiple: false,
        });
        const f = await h.getFile();
        return [[f.name, new Uint8Array(await f.arrayBuffer()), h]];
      } catch (e) {
        if (e && e.name === 'AbortError') return [];
        throw e;
      }
    },
    // the browser keeps the app's files (its disk, the songs saved in it) when it needs room
    keep: function () {
      const s = navigator.storage;
      if (window.orbKept || !s || !s.persist) return;
      window.orbKept = true;
      s.persisted().then((p) => p || s.persist()).catch(() => {});
    },
    // the browser's own Save dialog (Chrome, Edge): { name, handle }; null when cancelled.
    // One format: an .rbsx (Save to Local Machine As) or an .rbs (Export as .rbs). It opens in
    // the folder of the file saved last in this visit, else where the browser remembers.
    canSaveAs: function () { return typeof window.showSaveFilePicker === 'function'; },
    saveAs: async function (suggested, rbs) {
      const type = rbs
        ? { description: 'ReBirth song (.rbs)', accept: { 'application/octet-stream': ['.rbs'] } }
        : { description: 'ORB-338X song (.rbsx)', accept: { 'application/octet-stream': ['.rbsx'] } };
      const opts = {
        id: 'orb-save',
        suggestedName: suggested,
        types: [type],
        excludeAcceptAllOption: true,
      };
      const pick = async (o) => {
        const h = await window.showSaveFilePicker(o);
        window.orbLastSaved = h;
        return { name: h.name, handle: h };
      };
      try {
        if (window.orbLastSaved) {
          try {
            return await pick({ ...opts, startIn: window.orbLastSaved });
          } catch (e) {
            if (e && e.name === 'AbortError') return null;
            // (a file since gone: the folder the browser remembers)
          }
        }
        return await pick(opts);
      } catch (e) {
        if (e && e.name === 'AbortError') return null;
        throw e;
      }
    },
    // the bytes into the file the Save dialog chose
    writeTo: async function (handle, bytes) {
      // a file the Open dialog gave may be read only so far: the browser asks once
      const rw = { mode: 'readwrite' };
      if (handle.queryPermission && (await handle.queryPermission(rw)) !== 'granted'
        && (await handle.requestPermission(rw)) !== 'granted') {
        throw new Error('the browser was not allowed to write it');
      }
      const w = await handle.createWritable();
      await w.write(bytes);
      await w.close();
    },
    // the song dialogs' Share: the system's Share window, or a download without one
    share: function (name, bytes) {
      const file = new File([bytes], name, { type: 'application/octet-stream' });
      if (navigator.canShare && navigator.canShare({ files: [file] })) {
        navigator.share({ files: [file], title: name }).catch((e) => {
          if (!e || e.name !== 'AbortError') console.warn('ORB-338X share:', e);
        });
        return;
      }
      window.orbFiles.download(name, bytes);
    },
    download: function (name, bytes) {
      // the app on an iPhone's or iPad's home screen has no downloads: the Share sheet
      // ("Save to Files") instead
      const ios = /iPad|iPhone|iPod/.test(navigator.userAgent)
        || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
      const home = navigator.standalone === true || matchMedia('(display-mode: standalone)').matches;
      if (ios && home && navigator.canShare) {
        const file = new File([bytes], name, { type: 'application/octet-stream' });
        if (navigator.canShare({ files: [file] })) {
          navigator.share({ files: [file] }).catch((e) => {
            if (!e || e.name !== 'AbortError') console.warn('ORB-338X share:', e);
          });
          return;
        }
      }
      const url = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
      const a = document.createElement('a');
      a.href = url;
      a.download = name;
      a.style.display = 'none';
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
    },
  };
})();
