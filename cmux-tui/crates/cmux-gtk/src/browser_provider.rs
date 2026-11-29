//! Browser provider: a private headless Chrome leased to the session.
//!
//! The session shows browser tabs by streaming frames from a DevTools
//! endpoint that some local process registers. Upstream's Chromium build is
//! that process on other platforms; here Limux starts the installed
//! Chrome with its own profile and registers it, so agents automate exactly
//! the tabs the user sees.
//!
//! The lease lives on one control connection. It ends when that connection
//! closes, so this thread keeps the socket open for the life of the window.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CHROME_CANDIDATES: &[&str] =
    &["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"];
const PROVIDER_ID: &str = "limux";

/// Browser tabs the session currently has: tab id to the URL it should show.
pub type BrowserTabs = BTreeMap<String, String>;

enum Message {
    Tabs(BrowserTabs),
    /// The session was restarted: the old lease is gone with its connection.
    SessionRestarted,
    /// The window is closing: stop Chrome and end the thread.
    Shutdown,
}

#[derive(Clone)]
pub struct BrowserProvider {
    messages: mpsc::Sender<Message>,
}

impl BrowserProvider {
    /// Starts the provider thread. Chrome itself starts with the first
    /// browser tab, so a terminal-only session never pays for it.
    pub fn start(socket_path: PathBuf, report: impl Fn(String) + Send + 'static) -> Self {
        let (messages, inbox) = mpsc::channel::<Message>();
        thread::Builder::new()
            .name("limux-browser".into())
            .spawn(move || {
                let mut provider = Provider { socket_path, chrome: None, lease: None, targets: BTreeMap::new() };
                let mut wanted = BrowserTabs::new();
                while let Ok(first) = inbox.recv() {
                    for message in std::iter::once(first).chain(inbox.try_iter()) {
                        match message {
                            Message::Tabs(tabs) => wanted = tabs,
                            Message::SessionRestarted => provider.lease = None,
                            Message::Shutdown => {
                                provider.reset();
                                return;
                            }
                        }
                    }
                    if let Err(error) = provider.reconcile(&wanted) {
                        report(format!("Browser: {error}"));
                        // Start from a clean slate on the next change.
                        provider.reset();
                    }
                }
            })
            .expect("spawn browser provider thread");
        Self { messages }
    }

    /// A provider that does nothing. A remote session cannot reach a Chrome
    /// on this machine, so its windows offer none.
    pub fn disabled() -> Self {
        let (messages, _) = mpsc::channel::<Message>();
        Self { messages }
    }

    pub fn set_tabs(&self, tabs: BrowserTabs) {
        let _ = self.messages.send(Message::Tabs(tabs));
    }

    pub fn shutdown(&self) {
        let _ = self.messages.send(Message::Shutdown);
    }

    pub fn session_restarted(&self) {
        let _ = self.messages.send(Message::SessionRestarted);
    }
}

struct Chrome {
    child: Child,
    port: u16,
    endpoint: String,
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Provider {
    socket_path: PathBuf,
    chrome: Option<Chrome>,
    /// The control connection that holds the lease.
    lease: Option<BufReader<UnixStream>>,
    /// Session tab id to the DevTools target showing it.
    targets: BTreeMap<String, String>,
}

impl Provider {
    fn reset(&mut self) {
        self.lease = None;
        self.chrome = None;
        self.targets.clear();
    }

    fn reconcile(&mut self, wanted: &BrowserTabs) -> Result<(), String> {
        if wanted.is_empty() && self.chrome.is_none() {
            return Ok(());
        }
        if self.chrome.as_mut().is_some_and(|chrome| chrome.child.try_wait().ok().flatten().is_some()) {
            self.reset();
        }
        if self.chrome.is_none() {
            self.chrome = Some(start_chrome()?);
        }
        let port = self.chrome.as_ref().map_or(0, |chrome| chrome.port);

        let mut changed = self.lease.is_none();
        let stale: Vec<String> =
            self.targets.keys().filter(|tab| !wanted.contains_key(*tab)).cloned().collect();
        for tab in stale {
            if let Some(target) = self.targets.remove(&tab) {
                let _ = http(port, "GET", &format!("/json/close/{target}"));
                changed = true;
            }
        }
        for (tab, url) in wanted {
            if self.targets.contains_key(tab) {
                continue;
            }
            let body = http(port, "PUT", &format!("/json/new?{}", initial_url(url)))?;
            let target: Value = serde_json::from_str(&body)
                .map_err(|error| format!("uventet svar fra Chrome: {error}"))?;
            let id = target["id"].as_str().ok_or("Chrome oprettede ingen fane")?.to_owned();
            self.targets.insert(tab.clone(), id);
            changed = true;
        }
        if changed {
            self.register()?;
        }
        Ok(())
    }

    /// Publishes the complete target set; the session replaces the previous one.
    fn register(&mut self) -> Result<(), String> {
        let endpoint = self.chrome.as_ref().map(|c| c.endpoint.clone()).unwrap_or_default();
        if self.lease.is_none() {
            let stream = UnixStream::connect(&self.socket_path)
                .map_err(|error| format!("ingen forbindelse til motoren: {error}"))?;
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .map_err(|error| error.to_string())?;
            self.lease = Some(BufReader::new(stream));
        }
        let targets: Vec<Value> = self
            .targets
            .iter()
            .map(|(tab, target)| json!({"tab_id": tab, "target_id": target}))
            .collect();
        let request = json!({
            "id": 1,
            "cmd": "register-browser-provider",
            "provider_id": PROVIDER_ID,
            "endpoint": endpoint,
            "authentication": "none",
            "targets": targets,
        });
        let lease = self.lease.as_mut().ok_or("ingen forbindelse til motoren")?;
        writeln!(lease.get_mut(), "{request}").map_err(|error| error.to_string())?;
        let mut line = String::new();
        lease.read_line(&mut line).map_err(|error| error.to_string())?;
        let response: Value =
            serde_json::from_str(&line).map_err(|error| format!("uventet svar fra motoren: {error}"))?;
        if response["ok"].as_bool() == Some(true) {
            Ok(())
        } else {
            Err(format!("motoren afviste browser-udbyderen: {}", response["error"]))
        }
    }
}

/// Chrome's own pages cannot be opened through `/json/new`; start blank and
/// let the session navigate.
fn initial_url(url: &str) -> &str {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://") {
        url
    } else {
        "about:blank"
    }
}

fn profile_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("limux").join("chrome-profile")
}

fn start_chrome() -> Result<Chrome, String> {
    let profile = profile_dir();
    std::fs::create_dir_all(&profile).map_err(|error| error.to_string())?;
    let port_file = profile.join("DevToolsActivePort");
    let _ = std::fs::remove_file(&port_file);

    let mut child = None;
    for program in CHROME_CANDIDATES {
        let mut command = Command::new(program);
        // Chrome must not outlive the window, however the window ends. The
        // kernel delivers SIGTERM to Chrome when this process dies.
        // SAFETY: prctl is async-signal-safe and touches no memory of the
        // parent; it only sets a flag on the freshly forked child.
        unsafe {
            command.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let spawned = command
            .arg("--headless=new")
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.display()))
            .args(["--no-first-run", "--no-default-browser-check", "--hide-scrollbars", "about:blank"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(spawned) = spawned {
            child = Some(spawned);
            break;
        }
    }
    let mut child = child.ok_or("fandt hverken google-chrome eller chromium")?;

    // Chrome writes the chosen port and the browser endpoint path here.
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(text) = std::fs::read_to_string(&port_file) {
            let mut lines = text.lines();
            if let (Some(port), Some(path)) = (lines.next(), lines.next())
                && let Ok(port) = port.trim().parse::<u16>()
            {
                let endpoint = format!("ws://127.0.0.1:{port}{}", path.trim());
                return Ok(Chrome { child, port, endpoint });
            }
        }
        if Instant::now() > deadline || child.try_wait().ok().flatten().is_some() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Chrome startede ikke med et DevTools-endpoint".to_owned());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// One request to Chrome's DevTools HTTP endpoint on loopback.
fn http(port: u16, method: &str, path: &str) -> Result<String, String> {
    let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    write!(
        reader.get_mut(),
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|error| error.to_string())?;

    let mut status = String::new();
    reader.read_line(&mut status).map_err(|error| error.to_string())?;
    // Chrome keeps the connection open, so the body ends at Content-Length,
    // not at end of stream.
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).map_err(|error| error.to_string())?;
        let header = header.trim();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().map_err(|_| "ugyldig Content-Length fra Chrome")?;
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|error| error.to_string())?;
    if status.contains(" 200 ") {
        String::from_utf8(body).map_err(|error| error.to_string())
    } else {
        Err(format!("Chrome svarede: {}", status.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_file_urls_are_opened_directly() {
        assert_eq!(initial_url("https://example.com"), "https://example.com");
        assert_eq!(initial_url("file:///tmp/a.html"), "file:///tmp/a.html");
        assert_eq!(initial_url("chrome://settings"), "about:blank");
        assert_eq!(initial_url(""), "about:blank");
    }
}
