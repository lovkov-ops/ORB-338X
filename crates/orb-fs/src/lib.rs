//! The file access of the UI and of the export (this fork): `std::fs` on the desktop, and in the
//! web app (wasm32) an in-memory disk the page keeps in the browser's storage.
//!
//! The functions are those of `std::fs` and `Path` the callers used, with the same errors. In
//! the web app every path is absolute (`/Songs/a.rbs`); a write creates the missing folders, and
//! each change goes to the hook ([`set_hook`]) that stores it in the browser.

use std::io;
use std::path::{Path, PathBuf};

/// One entry of [`read_dir`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub is_dir: bool,
    /// The size of a file in bytes.
    pub len: u64,
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;

    pub fn read(p: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(p)
    }
    pub fn write(p: &Path, bytes: &[u8]) -> io::Result<()> {
        std::fs::write(p, bytes)
    }
    pub fn rename(a: &Path, b: &Path) -> io::Result<()> {
        std::fs::rename(a, b)
    }
    pub fn remove_file(p: &Path) -> io::Result<()> {
        std::fs::remove_file(p)
    }
    pub fn create_dir_all(p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(p)
    }
    pub fn read_dir(p: &Path) -> io::Result<Vec<Entry>> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(p)? {
            let Ok(e) = e else { continue };
            let path = e.path();
            // a broken link or an entry that cannot be read is left out
            let Ok(md) = std::fs::metadata(&path) else {
                continue;
            };
            v.push(Entry {
                path,
                is_dir: md.is_dir(),
                len: md.len(),
            });
        }
        Ok(v)
    }
    pub fn is_dir(p: &Path) -> bool {
        p.is_dir()
    }
    pub fn is_file(p: &Path) -> bool {
        p.is_file()
    }
    pub fn readonly(p: &Path) -> bool {
        std::fs::metadata(p).is_ok_and(|m| m.permissions().readonly())
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Component;

    use super::*;

    #[derive(Default)]
    struct Disk {
        files: BTreeMap<PathBuf, Vec<u8>>,
        dirs: BTreeSet<PathBuf>,
        hook: Option<Hook>,
    }

    type Hook = Box<dyn Fn(&Change)>;

    thread_local! {
        static DISK: RefCell<Disk> = RefCell::new(Disk::default());
    }

    /// `p` absolute, without `.` and `..`; `None` for a relative path.
    fn norm(p: &Path) -> Option<PathBuf> {
        if !p.has_root() {
            return None;
        }
        let mut out = PathBuf::from("/");
        for c in p.components() {
            match c {
                Component::Normal(n) => out.push(n),
                Component::ParentDir => {
                    out.pop();
                }
                _ => {}
            }
        }
        Some(out)
    }

    fn not_found(p: &Path) -> io::Error {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("{}: no such file", p.display()),
        )
    }

    fn key(p: &Path) -> io::Result<PathBuf> {
        norm(p).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "a path in the web app is absolute",
            )
        })
    }

    impl Disk {
        fn is_dir(&self, p: &Path) -> bool {
            p == Path::new("/") || self.dirs.contains(p)
        }
        fn tell(&self, c: Change) {
            if let Some(h) = &self.hook {
                h(&c);
            }
        }
        fn mkdirs(&mut self, p: &Path) {
            let mut cur = PathBuf::from("/");
            for c in p.components().skip(1) {
                cur.push(c);
                if self.dirs.insert(cur.clone()) {
                    self.tell(Change::Dir(cur.clone()));
                }
            }
        }
    }

    pub fn read(p: &Path) -> io::Result<Vec<u8>> {
        let k = key(p)?;
        DISK.with(|d| d.borrow().files.get(&k).cloned())
            .ok_or_else(|| not_found(p))
    }
    pub fn write(p: &Path, bytes: &[u8]) -> io::Result<()> {
        let k = key(p)?;
        DISK.with(|d| {
            let mut d = d.borrow_mut();
            if d.is_dir(&k) {
                return Err(io::Error::other(format!("{}: is a folder", p.display())));
            }
            if let Some(parent) = k.parent() {
                d.mkdirs(parent);
            }
            d.files.insert(k.clone(), bytes.to_vec());
            d.tell(Change::Put(k, bytes.to_vec()));
            Ok(())
        })
    }
    pub fn rename(a: &Path, b: &Path) -> io::Result<()> {
        let bytes = read(a)?;
        write(b, &bytes)?;
        remove_file(a)
    }
    pub fn remove_file(p: &Path) -> io::Result<()> {
        let k = key(p)?;
        DISK.with(|d| {
            let mut d = d.borrow_mut();
            if d.files.remove(&k).is_none() {
                return Err(not_found(p));
            }
            d.tell(Change::Remove(k));
            Ok(())
        })
    }
    pub fn create_dir_all(p: &Path) -> io::Result<()> {
        let k = key(p)?;
        DISK.with(|d| d.borrow_mut().mkdirs(&k));
        Ok(())
    }
    pub fn read_dir(p: &Path) -> io::Result<Vec<Entry>> {
        let k = key(p)?;
        DISK.with(|d| {
            let d = d.borrow();
            if !d.is_dir(&k) {
                return Err(not_found(p));
            }
            let child = |q: &PathBuf| q.parent() == Some(k.as_path());
            let mut v: Vec<Entry> = d
                .dirs
                .iter()
                .filter(|q| child(q))
                .map(|q| Entry {
                    path: q.clone(),
                    is_dir: true,
                    len: 0,
                })
                .collect();
            v.extend(
                d.files
                    .iter()
                    .filter(|(q, _)| child(q))
                    .map(|(q, b)| Entry {
                        path: q.clone(),
                        is_dir: false,
                        len: b.len() as u64,
                    }),
            );
            Ok(v)
        })
    }
    pub fn is_dir(p: &Path) -> bool {
        norm(p).is_some_and(|k| DISK.with(|d| d.borrow().is_dir(&k)))
    }
    pub fn is_file(p: &Path) -> bool {
        norm(p).is_some_and(|k| DISK.with(|d| d.borrow().files.contains_key(&k)))
    }
    pub fn readonly(_p: &Path) -> bool {
        false
    }

    /// See [`super::set_hook`].
    pub fn set_hook(hook: Hook) {
        DISK.with(|d| d.borrow_mut().hook = Some(hook));
    }

    /// See [`super::forget_tree`].
    pub fn forget_tree(p: &Path) {
        let Some(k) = norm(p) else { return };
        DISK.with(|d| {
            let mut d = d.borrow_mut();
            d.files.retain(|q, _| !q.starts_with(&k));
            d.dirs.retain(|q| !q.starts_with(&k));
        });
    }

    /// See [`super::preload`].
    pub fn preload(p: &Path, bytes: Option<Vec<u8>>) {
        let Some(k) = norm(p) else { return };
        DISK.with(|d| {
            let mut d = d.borrow_mut();
            let hook = d.hook.take();
            match bytes {
                Some(b) => {
                    if let Some(parent) = k.parent() {
                        d.mkdirs(parent);
                    }
                    d.files.insert(k, b);
                }
                None => d.mkdirs(&k),
            }
            d.hook = hook;
        });
    }
}

/// A change of the web app's disk, for the hook that stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A file written (its whole contents).
    Put(PathBuf, Vec<u8>),
    /// A file removed.
    Remove(PathBuf),
    /// A folder made.
    Dir(PathBuf),
}

/// The web app: `hook` gets every change of the disk from now on.
#[cfg(target_arch = "wasm32")]
pub fn set_hook(hook: Box<dyn Fn(&Change)>) {
    imp::set_hook(hook)
}

/// The web app: drops a folder and all in it from the disk, without the hook (a computer folder
/// read again, or let go).
#[cfg(target_arch = "wasm32")]
pub fn forget_tree(p: &Path) {
    imp::forget_tree(p)
}

/// The web app: puts a stored file (`Some`) or folder (`None`) on the disk, without the hook.
#[cfg(target_arch = "wasm32")]
pub fn preload(p: &Path, bytes: Option<Vec<u8>>) {
    imp::preload(p, bytes)
}

pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    imp::read(p.as_ref())
}

pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(p)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write(p: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    imp::write(p.as_ref(), bytes.as_ref())
}

pub fn rename(a: impl AsRef<Path>, b: impl AsRef<Path>) -> io::Result<()> {
    imp::rename(a.as_ref(), b.as_ref())
}

pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    imp::remove_file(p.as_ref())
}

pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    imp::create_dir_all(p.as_ref())
}

pub fn copy(a: impl AsRef<Path>, b: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(a)?;
    write(b, &bytes)?;
    Ok(bytes.len() as u64)
}

/// The entries of a folder (unsorted), each with whether it is a folder.
pub fn read_dir(p: impl AsRef<Path>) -> io::Result<Vec<Entry>> {
    imp::read_dir(p.as_ref())
}

pub fn is_dir(p: impl AsRef<Path>) -> bool {
    imp::is_dir(p.as_ref())
}

pub fn is_file(p: impl AsRef<Path>) -> bool {
    imp::is_file(p.as_ref())
}

pub fn exists(p: impl AsRef<Path>) -> bool {
    is_dir(&p) || is_file(&p)
}

/// Whether a folder or file may not be written.
pub fn readonly(p: impl AsRef<Path>) -> bool {
    imp::readonly(p.as_ref())
}
