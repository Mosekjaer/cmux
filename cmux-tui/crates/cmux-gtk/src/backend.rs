//! Threads between the blocking SDK and the GTK main loop.
//!
//! The SDK is blocking, so nothing here runs on the main thread:
//!
//! - one event thread owns the connection, reconnects, and forwards the
//!   session's snapshot and deltas;
//! - one command thread runs mutations in the order the UI issued them, so
//!   keystrokes cannot overtake each other;
//! - one thread per attached terminal reads its render stream and applies the
//!   viewer resizes, which must happen on the stream's own connection.

use std::sync::mpsc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

use cmux::{
    BrowserAttachOptions, BrowserAttachmentItem, BrowserId, Client, Config, EventStreamOptions,
    PixelSize, ResourceChange, ResourceSnapshot, SessionEvent, SidebarEnsureOptions,
    SidebarViewItem, Size, StreamPoll,
    TerminalAttachOptions, TerminalAttachmentItem, TerminalId,
};

pub enum UiEvent {
    Connected(Box<ResourceSnapshot>),
    Delta(Vec<ResourceChange>),
    Disconnected(String),
    Terminal { id: String, item: TerminalAttachmentItem },
    /// `attachment` tells the stream that ended apart from a newer one of
    /// the same terminal.
    TerminalEnded { id: String, attachment: u64, error: Option<String> },
    Browser { id: String, item: BrowserAttachmentItem },
    BrowserEnded { id: String, error: Option<String> },
    Sidebar(SidebarViewItem),
    /// The sidebar plugin's stream ended; an error says why, and a session
    /// without a plugin ends it at once.
    SidebarEnded(Option<String>),
    /// A mutation the user asked for failed; shown as a toast.
    Failed(String),
}

type Job = Box<dyn FnOnce(&Client) -> cmux::Result<()> + Send>;

#[derive(Clone)]
pub struct Backend {
    config: Config,
    slot: Arc<RwLock<Option<Client>>>,
    jobs: mpsc::Sender<Job>,
    ui: async_channel::Sender<UiEvent>,
    /// Set when the window is gone; the threads then end.
    stopped: Arc<AtomicBool>,
}

/// Sends viewer sizes to the thread that owns a terminal's render stream.
pub struct TerminalLink {
    sizes: mpsc::Sender<Size>,
    /// Identifies this attachment among all of the process.
    pub serial: u64,
}

fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl TerminalLink {
    pub fn resize(&self, size: Size) {
        // The reader may already have ended; a dropped size is then moot.
        let _ = self.sizes.send(size);
    }
}

/// Sends viewer sizes to the thread that owns a browser's frame stream.
pub struct BrowserLink {
    sizes: mpsc::Sender<PixelSize>,
}

impl BrowserLink {
    pub fn resize(&self, size: PixelSize) {
        let _ = self.sizes.send(size);
    }
}

impl Backend {
    pub fn start(session: &str) -> (Self, async_channel::Receiver<UiEvent>) {
        Self::start_at(Config::from_env_or_default_session(session))
    }

    /// Connects to the session behind an exact socket.
    pub fn start_socket(socket: &std::path::Path) -> (Self, async_channel::Receiver<UiEvent>) {
        Self::start_at(Config::from_socket_path(socket))
    }

    fn start_at(config: Config) -> (Self, async_channel::Receiver<UiEvent>) {
        let (ui, ui_rx) = async_channel::unbounded();
        let (jobs, jobs_rx) = mpsc::channel::<Job>();
        let slot: Arc<RwLock<Option<Client>>> = Arc::new(RwLock::new(None));
        let backend =
            Self { config, slot, jobs, ui, stopped: Arc::new(AtomicBool::new(false)) };

        let events = backend.clone();
        thread::Builder::new()
            .name("limux-events".into())
            .spawn(move || events.run_events())
            .expect("spawn event thread");

        let commands = backend.clone();
        thread::Builder::new()
            .name("limux-commands".into())
            .spawn(move || commands.run_commands(&jobs_rx))
            .expect("spawn command thread");

        (backend, ui_rx)
    }

    /// Ends the connection and the threads of a window that closed.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut slot) = self.slot.write() {
            *slot = None;
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn socket_path(&self) -> String {
        self.config.socket_path.display().to_string()
    }

    pub fn socket(&self) -> std::path::PathBuf {
        self.config.socket_path.clone()
    }

    /// Reports a failure from a helper thread as a toast.
    pub fn report(&self, message: String) {
        eprintln!("limux: {message}");
        self.emit(UiEvent::Failed(message));
    }

    fn client(&self) -> Option<Client> {
        self.slot.read().ok().and_then(|slot| slot.clone())
    }

    fn emit(&self, event: UiEvent) {
        // The receiver lives as long as the application.
        let _ = self.ui.send_blocking(event);
    }

    fn run_events(&self) {
        while !self.is_stopped() {
            let error = match self.stream_session() {
                Ok(()) => "sessionens hændelsesstrøm sluttede".to_owned(),
                Err(error) => error.to_string(),
            };
            if let Ok(mut slot) = self.slot.write() {
                *slot = None;
            }
            if self.is_stopped() {
                return;
            }
            self.emit(UiEvent::Disconnected(error));
            thread::sleep(Duration::from_secs(2));
        }
    }

    fn stream_session(&self) -> cmux::Result<()> {
        let client = Client::connect(self.config.clone())?;
        let mut stream = client.current_session().events(EventStreamOptions::default())?;
        if let Ok(mut slot) = self.slot.write() {
            *slot = Some(client);
        }
        while !self.is_stopped() {
            let item = match stream.next_timeout(Duration::from_millis(500))? {
                StreamPoll::Item(item) => item,
                StreamPoll::TimedOut => continue,
                StreamPoll::End => break,
            };
            match item.value {
                SessionEvent::Snapshot(event) => {
                    self.emit(UiEvent::Connected(Box::new(event.snapshot)));
                }
                SessionEvent::Delta(event) => self.emit(UiEvent::Delta(event.changes)),
                SessionEvent::Unknown { .. } => {}
            }
        }
        Ok(())
    }

    fn run_commands(&self, jobs: &mpsc::Receiver<Job>) {
        while !self.is_stopped() {
            let job = match jobs.recv_timeout(Duration::from_millis(500)) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            let Some(client) = self.client() else {
                continue;
            };
            if let Err(error) = job(&client) {
                eprintln!("limux: {error}");
                self.emit(UiEvent::Failed(error.to_string()));
            }
        }
    }

    /// Queues one mutation. Jobs run in submission order on one thread.
    pub fn run(&self, job: impl FnOnce(&Client) -> cmux::Result<()> + Send + 'static) {
        let _ = self.jobs.send(Box::new(job));
    }

    /// Attaches the server-rendered stream of one terminal.
    pub fn attach_terminal(&self, id: TerminalId, size: Size) -> TerminalLink {
        let (sizes, sizes_rx) = mpsc::channel::<Size>();
        let backend = self.clone();
        let key = id.as_str().to_owned();
        let serial = next_serial();
        thread::Builder::new()
            .name("limux-terminal".into())
            .spawn(move || {
                let error = backend.stream_terminal(id, size, &sizes_rx).err();
                backend.emit(UiEvent::TerminalEnded {
                    id: key,
                    attachment: serial,
                    error: error.map(|error| error.to_string()),
                });
            })
            .expect("spawn terminal thread");
        TerminalLink { sizes, serial }
    }

    fn stream_terminal(
        &self,
        id: TerminalId,
        size: Size,
        sizes: &mpsc::Receiver<Size>,
    ) -> cmux::Result<()> {
        let Some(client) = self.client() else {
            return Ok(());
        };
        let key = id.as_str().to_owned();
        let terminal = client.current_session().terminal(id);
        let mut attachment = terminal
            .attach(TerminalAttachOptions { size: Some(size), read_only: None })?;
        // Attaching records the viewport but does not move the PTY grid; the
        // explicit resize is what makes this view drive the terminal's size.
        attachment.resize(size)?;
        loop {
            let mut latest = None;
            loop {
                match sizes.try_recv() {
                    Ok(size) => latest = Some(size),
                    Err(mpsc::TryRecvError::Empty) => break,
                    // The view was dropped: stop reading and release the lease.
                    Err(mpsc::TryRecvError::Disconnected) => {
                        let _ = attachment.release();
                        let _ = attachment.cancel();
                        return Ok(());
                    }
                }
            }
            if let Some(size) = latest {
                attachment.resize(size)?;
            }
            match attachment.next_timeout(Duration::from_millis(16))? {
                StreamPoll::Item(item) => {
                    self.emit(UiEvent::Terminal { id: key.clone(), item: item.value });
                }
                StreamPoll::TimedOut => {}
                StreamPoll::End => return Ok(()),
            }
        }
    }

    /// Attaches the session's sidebar plugin, sized to the view.
    pub fn attach_sidebar(&self, size: Size) -> TerminalLink {
        let (sizes, sizes_rx) = mpsc::channel::<Size>();
        let backend = self.clone();
        thread::Builder::new()
            .name("limux-sidebar".into())
            .spawn(move || {
                let error = backend.stream_sidebar(size, &sizes_rx).err();
                backend.emit(UiEvent::SidebarEnded(error.map(|error| error.to_string())));
            })
            .expect("spawn sidebar thread");
        TerminalLink { sizes, serial: next_serial() }
    }

    fn stream_sidebar(&self, size: Size, sizes: &mpsc::Receiver<Size>) -> cmux::Result<()> {
        let Some(client) = self.client() else {
            return Ok(());
        };
        let session = client.current_session();
        // Fails when the session has no sidebar plugin configured.
        session.ensure_sidebar_view(SidebarEnsureOptions { size, relaunch: None })?;
        let view = session.current_sidebar_view();
        let mut stream = view.attach()?;
        loop {
            let mut latest = None;
            loop {
                match sizes.try_recv() {
                    Ok(size) => latest = Some(size),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            if let Some(size) = latest {
                view.resize(size)?;
            }
            if self.is_stopped() {
                return Ok(());
            }
            match stream.next_timeout(Duration::from_millis(16))? {
                StreamPoll::Item(item) => self.emit(UiEvent::Sidebar(item.value)),
                StreamPoll::TimedOut => {}
                StreamPoll::End => return Ok(()),
            }
        }
    }

    /// Attaches the frame stream of one browser tab.
    pub fn attach_browser(&self, id: BrowserId, size: PixelSize) -> BrowserLink {
        let (sizes, sizes_rx) = mpsc::channel::<PixelSize>();
        let backend = self.clone();
        let key = id.as_str().to_owned();
        thread::Builder::new()
            .name("limux-browser-view".into())
            .spawn(move || {
                let error = backend.stream_browser(id, size, &sizes_rx).err();
                backend.emit(UiEvent::BrowserEnded {
                    id: key,
                    error: error.map(|error| error.to_string()),
                });
            })
            .expect("spawn browser view thread");
        BrowserLink { sizes }
    }

    fn stream_browser(
        &self,
        id: BrowserId,
        size: PixelSize,
        sizes: &mpsc::Receiver<PixelSize>,
    ) -> cmux::Result<()> {
        let Some(client) = self.client() else {
            return Ok(());
        };
        let key = id.as_str().to_owned();
        let browser = client.current_session().browser(id);
        let mut attachment = browser.attach(BrowserAttachOptions { size: Some(size) })?;
        attachment.resize(size)?;
        loop {
            let mut latest = None;
            loop {
                match sizes.try_recv() {
                    Ok(size) => latest = Some(size),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        let _ = attachment.release();
                        let _ = attachment.cancel();
                        return Ok(());
                    }
                }
            }
            if let Some(size) = latest {
                attachment.resize(size)?;
            }
            match attachment.next_timeout(Duration::from_millis(16))? {
                StreamPoll::Item(item) => {
                    self.emit(UiEvent::Browser { id: key.clone(), item: item.value });
                }
                StreamPoll::TimedOut => {}
                StreamPoll::End => return Ok(()),
            }
        }
    }
}
