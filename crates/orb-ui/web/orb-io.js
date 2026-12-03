// The web app's files (crates/orb-ui/src/web.rs): the app's disk kept in the browser's storage
// (IndexedDB), and files moved to and from the computer (a file picker, a download).
(function () {
  const DB = 'orb-338x';
  const STORE = 'files';
  let opened = null;

  function db() {
    if (!opened) {
      opened = new Promise((resolve, reject) => {
        const r = indexedDB.open(DB, 1);
        r.onupgradeneeded = () => r.result.createObjectStore(STORE);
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

  window.orbFiles = {
    // the files the user picks, as [name, Uint8Array]; [] when the picker is cancelled
    pick: function (accept, multiple) {
      return new Promise((resolve) => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = accept;
        input.multiple = multiple;
        input.style.display = 'none';
        document.body.appendChild(input);
        let done = false;
        const finish = async () => {
          if (done) return;
          done = true;
          const out = [];
          for (const f of Array.from(input.files || [])) {
            out.push([f.name, new Uint8Array(await f.arrayBuffer())]);
          }
          input.remove();
          resolve(out);
        };
        input.addEventListener('change', finish);
        input.addEventListener('cancel', finish);
        input.click();
      });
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
