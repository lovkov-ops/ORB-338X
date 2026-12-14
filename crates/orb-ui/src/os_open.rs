//! This fork: songs the system asks the app to open while it runs or as it starts.
//!
//! - macOS: a double click on a song in the Finder (or `open -a ORB-338X song.rbsx`) sends the app
//!   the "open documents" Apple Event, not a command line argument. [`listen`] takes it.
//! - Windows and Linux: the system starts the program with the song as its argument. A second start
//!   while the app runs hands the song to it and ends ([`instance`]).
//!
//! Either way the song waits in a queue that the app takes each frame ([`take`]); it opens as
//! File > Open does, with unsaved changes asking first.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

/// The app's context: a song that comes wakes it.
pub fn set_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

/// Asks the app for a frame (from any thread).
pub fn wake() {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// A song the system asks to open.
pub fn push(path: PathBuf) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    if let Some(ctx) = CONTEXT.get() {
        // (macOS brings the app forward by itself)
        if !cfg!(target_os = "macos") {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint();
    }
}

/// The songs asked for since the last call, the first first.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// macOS: takes the "open documents" Apple Event from now on. Called before the event loop
/// runs: the handler goes in as the app finishes launching (AppKit puts its own in then), so
/// the song of a start by a double click comes too.
#[cfg(target_os = "macos")]
pub fn listen() {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{ClassType, define_class, msg_send, sel};
    use objc2_foundation::{
        NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString,
    };

    /// `kCoreEventClass`, `kAEOpenDocuments`, `keyDirectObject` (four-character codes).
    const CORE: u32 = u32::from_be_bytes(*b"aevt");
    const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "OrbOpenDocuments"]
        struct Listener;

        impl Listener {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish_launching(&self, _note: &NSNotification) {
                let manager = NSAppleEventManager::sharedAppleEventManager();
                let this: &AnyObject = self.as_ref();
                let _: () = unsafe {
                    msg_send![&manager, setEventHandler: this,
                        andSelector: sel!(openDocuments:withReply:),
                        forEventClass: CORE, andEventID: OPEN_DOCUMENTS]
                };
            }

            #[unsafe(method(openDocuments:withReply:))]
            fn open_documents(
                &self,
                event: &NSAppleEventDescriptor,
                _reply: &NSAppleEventDescriptor,
            ) {
                let list: Option<Retained<NSAppleEventDescriptor>> =
                    unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
                let Some(list) = list else {
                    return;
                };
                // (the items count from 1)
                for i in 1..=list.numberOfItems() {
                    let url = list.descriptorAtIndex(i).and_then(|d| d.fileURLValue());
                    if let Some(path) = url.and_then(|u| u.to_file_path()) {
                        push(path);
                    }
                }
            }
        }
    );

    let listener: Retained<Listener> = unsafe { msg_send![Listener::class(), new] };
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    let this: &AnyObject = listener.as_ref();
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            this,
            sel!(willFinishLaunching:),
            Some(&name),
            None,
        );
    }
    // the center and the event manager do not keep it: it lives as long as the app
    std::mem::forget(listener);
}

/// Windows and Linux: one app at a time takes the songs the system opens. The running app
/// listens on a port of this computer only (127.0.0.1), written to the file `instance` beside
/// the settings; a second start with a song sends it the song's path there and ends.
pub mod instance {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// What a message starts with: another program on the port is not answered.
    const HELLO: &str = "ORB-338X open\t";
    const OK: &str = "ok";
    const WAIT: Duration = Duration::from_millis(800);

    /// The file with the running app's port, beside the settings (so the trial version has its
    /// own).
    pub fn port_file() -> Option<PathBuf> {
        crate::settings::default_file().map(|f| f.with_file_name("instance"))
    }

    /// Hands `song` to the app that runs; true when it took it (then this start ends).
    pub fn hand_over(song: &Path) -> bool {
        let Some(port) = port_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| t.trim().parse::<u16>().ok())
        else {
            return false;
        };
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let Ok(mut stream) = TcpStream::connect_timeout(&at, WAIT) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(WAIT));
        let _ = stream.set_write_timeout(Some(WAIT));
        let path = std::path::absolute(song).unwrap_or_else(|_| song.to_path_buf());
        if writeln!(stream, "{HELLO}{}", path.to_string_lossy()).is_err() {
            return false;
        }
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == OK
    }

    /// Takes the songs later starts hand over, from now on (a thread); false when there is no
    /// port or no place for its file.
    pub fn serve() -> bool {
        let (Some(file), Ok(listener)) = (port_file(), TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
        else {
            return false;
        };
        let Ok(port) = listener.local_addr().map(|a| a.port()) else {
            return false;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&file, port.to_string()).is_err() {
            return false;
        }
        std::thread::Builder::new()
            .name("open-songs".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    take_one(stream);
                }
            })
            .is_ok()
    }

    /// One message: a song's path, answered `ok`.
    fn take_one(stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(WAIT));
        let mut line = String::new();
        let mut reader = BufReader::new(&stream).take(64 * 1024);
        if reader.read_line(&mut line).is_err() {
            return;
        }
        let Some(path) = line.trim_end_matches(['\r', '\n']).strip_prefix(HELLO) else {
            return;
        };
        super::push(PathBuf::from(path));
        let _ = writeln!(&stream, "{OK}");
    }
}
