//! Choosing a file. Windows' own window for that runs on a thread of its own, so that this can still lock while it's open.

use super::*;
use std::sync::atomic::AtomicU32;

/// Opens the window and waits for it: over which, and whether there may be more than one file. None were chosen if it's empty.
pub(super) type Ask = Arc<dyn Fn(Window, bool) -> Vec<PathBuf> + Send + Sync>;

/// Where the files are to go. If that isn't open any more by then, nowhere.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Whose {
    Adding,
    /// The account that's being changed, or None for a new one.
    Form(Option<String>),
    /// Someone whose confirmations can't be asked for without it.
    Confirmations(String),
}

/// The window that's open now. Letting go of this closes it, and what's chosen in it after that is lost.
pub(super) struct Chooser {
    whose: Whose,
    thread: Arc<AtomicU32>,
    up: Arc<AtomicBool>,
    files: mpsc::Receiver<Vec<PathBuf>>,
}

impl Drop for Chooser {
    fn drop(&mut self) {
        let (thread, up) = (self.thread.clone(), self.up.clone());
        if !up.load(Ordering::Relaxed) {
            return;
        }
        // It may not be there yet, or be asking something itself first.
        std::thread::spawn(move || {
            for _ in 0..200 {
                if !up.load(Ordering::Relaxed) {
                    return;
                }
                platform::close_dialogs(thread.load(Ordering::Relaxed));
                std::thread::sleep(Duration::from_millis(50));
            }
        });
    }
}

/// Says that it's gone, whichever way that went.
struct Up(Arc<AtomicBool>);

impl Drop for Up {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

const KINDS: (&str, &[&str]) = ("maFile", &["maFile", "json", "txt"]);

#[cfg(not(windows))]
pub(super) fn ask(_: Window, many: bool) -> Vec<PathBuf> {
    use popup::around;
    if many { around::pick_many("Choose files", &[KINDS]) } else { around::pick("Choose a file", false, &[KINDS]).into_iter().collect() }
}

#[cfg(windows)]
pub(super) fn ask(window: Window, many: bool) -> Vec<PathBuf> {
    let dialog = rfd::FileDialog::new().set_parent(&window).add_filter(KINDS.0, KINDS.1);
    if many { dialog.pick_files().unwrap_or_default() } else { dialog.pick_file().into_iter().collect() }
}

impl App {
    /// Never two at once, also while one that was let go of is still closing.
    pub(super) fn choose(&mut self, whose: Whose) {
        if self.choosing.swap(true, Ordering::Relaxed) {
            return;
        }
        let (send, files) = mpsc::channel();
        let thread = Arc::new(AtomicU32::new(0));
        let (up, here, ask, window, ctx) = (Up(self.choosing.clone()), thread.clone(), self.ask.clone(), self.window, self.ctx.clone());
        let many = !matches!(whose, Whose::Form(_));
        std::thread::spawn(move || {
            here.store(platform::this_thread(), Ordering::Relaxed);
            let _ = send.send(ask(window, many));
            drop(up);
            ctx.request_repaint();
        });
        self.chooser = Some(Chooser { whose, thread, up: self.choosing.clone(), files });
    }

    pub(super) fn take_chosen(&mut self) {
        let Some(chooser) = &self.chooser else { return };
        let files = match chooser.files.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            files => files.unwrap_or_default(),
        };
        let whose = chooser.whose.clone();
        self.chooser = None;
        // Whoever was choosing was here all along.
        self.active = Instant::now();
        if !files.is_empty() && self.lock.is_some() {
            self.use_files(&whose, &files);
        }
    }
}
