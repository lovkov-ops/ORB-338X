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
      return new Promise((resolve) => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = accept;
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
    // the browser's own Save dialog (Chrome, Edge): { name, handle }; null when cancelled
    canSaveAs: function () { return typeof window.showSaveFilePicker === 'function'; },
    saveAs: async function (suggested, rbsFirst) {
      const type = (what, ext) => ({ description: what, accept: { 'application/octet-stream': [ext] } });
      const rbsx = type('ORB-338X song (.rbsx)', '.rbsx');
      const rbs = type('ReBirth song (.rbs)', '.rbs');
      try {
        const h = await window.showSaveFilePicker({
          id: 'orb-save',
          suggestedName: suggested,
          types: rbsFirst ? [rbs, rbsx] : [rbsx, rbs],
          excludeAcceptAllOption: true,
        });
        return { name: h.name, handle: h };
      } catch (e) {
        if (e && e.name === 'AbortError') return null;
        throw e;
      }
    },
    // the bytes into the file the Save dialog chose
    writeTo: async function (handle, bytes) {
      const w = await handle.createWritable();
      await w.write(bytes);
      await w.close();
    },
    download: function (name, bytes) {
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
