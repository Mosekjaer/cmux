//! A session on another machine, reached over SSH.
//!
//! `cmux-tui remote ssh HOST --headless` keeps the SSH link and offers the
//! remote session on a local socket, which a window then uses like any
//! session. The remote account needs the same `cmux-tui` build in
//! `~/.local/bin`.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// How long SSH, the probe of the remote binary and the handshake may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

/// A live SSH link. Dropping it ends the link; the remote session and its
/// terminals keep running on the other machine.
pub struct Remote {
    pub host: String,
    pub socket: PathBuf,
    child: Child,
}

impl Drop for Remote {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Whether `host` can be handed to ssh as a destination: `[user@]host[:port]`
/// or an alias from the SSH configuration, never an option.
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && host.chars().all(|c| c.is_ascii_alphanumeric() || "@.:_-[]".contains(c))
}

/// Session names are single words, as `cmux-tui --session` expects.
pub fn valid_session(session: &str) -> bool {
    !session.is_empty()
        && !session.starts_with('-')
        && session.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub fn engine_binary() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("cmux-tui")))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("cmux-tui"))
}

/// A short socket path: Unix socket paths are limited to about 100 bytes.
fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    dir.join(format!("limux-ssh-{}-{stamp}.sock", std::process::id()))
}

/// A link that was started and has not answered yet.
pub struct Pending {
    host: String,
    socket: PathBuf,
    child: Child,
}

/// Starts the link. Call this on a thread that lives as long as the
/// application: the child is told to end when the thread that started it
/// does. [`Pending::wait`] then blocks and belongs on a worker thread.
pub fn start(host: &str, session: &str) -> Result<Pending, String> {
    if !valid_host(host) {
        return Err(format!("\u{201c}{host}\u{201d} er ikke en gyldig SSH-vært"));
    }
    if !valid_session(session) {
        return Err(format!("\u{201c}{session}\u{201d} er ikke et gyldigt sessionsnavn"));
    }
    let socket = socket_path();
    let mut command = Command::new(engine_binary());
    command
        .args(["remote", "ssh", host, "--session", session, "--headless", "--json"])
        .arg("--local-socket")
        .arg(&socket)
        // No terminal is attached, so a password prompt could never be answered.
        .args(["--ssh-arg", "-oBatchMode=yes", "--ssh-arg", "-oConnectTimeout=10"])
        // Unlimited retries would hide a host that cannot be reached at all.
        .args(["--reconnect-attempts", "6"]);
    // Extra ssh arguments for tests that use their own SSH configuration.
    for extra in std::env::var("LIMUX_SSH_ARGS").unwrap_or_default().split_whitespace() {
        command.args(["--ssh-arg", extra]);
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: prctl is async-signal-safe and only sets a flag on the forked
    // child, so the link ends when this process dies.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn().map_err(|error| format!("Kunne ikke starte cmux-tui: {error}"))?;
    Ok(Pending { host: host.to_owned(), socket, child })
}

impl Pending {
    /// Waits until the remote session answers.
    pub fn wait(self) -> Result<Remote, String> {
        let Self { host, socket, mut child } = self;
        let host = host.as_str();
    // Both pipes are read to the end so the child never blocks on them.
    let errors = Arc::new(Mutex::new(String::new()));
    if let Some(mut stderr) = child.stderr.take() {
        let errors = errors.clone();
        thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            if let Ok(mut errors) = errors.lock() {
                *errors = text;
            }
        });
    }
    let (lines, lines_rx) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                // After the receiver is gone the lines are only drained.
                let _ = lines.send(line);
            }
        });
    }

    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let failure = loop {
        match lines_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) if connected(&line) => {
                    return Ok(Remote { host: host.to_owned(), socket, child });
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                break format!("Ingen forbindelse til {host} efter {} sekunder", CONNECT_TIMEOUT.as_secs());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // The child closed its output: it gave up. Its last words say why.
                let _ = child.wait();
                thread::sleep(Duration::from_millis(100));
                let text = errors.lock().map(|text| text.trim().to_owned()).unwrap_or_default();
                let reason = text.lines().last().unwrap_or("cmux-tui remote ssh sluttede").to_owned();
                break format!("{host}: {reason}");
            }
        }
    };
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(&socket);
        Err(failure)
    }
}

/// Whether a line of the link's JSON output reports the session as reachable.
fn connected(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line).is_ok_and(|event| {
        event["event"] == "connection-snapshot" && event["connection"]["state"] == "connected"
    })
}

#[cfg(test)]
mod tests {
    use super::{connected, valid_host, valid_session};

    #[test]
    fn hosts_are_destinations_not_options() {
        assert!(valid_host("me@build-box.example:2222"));
        assert!(valid_host("alias"));
        assert!(valid_host("[fd7a::10]"));
        assert!(!valid_host("-oProxyCommand=evil"));
        assert!(!valid_host("host name"));
        assert!(!valid_host("host;rm"));
        assert!(!valid_host(""));
        assert!(valid_session("dev-1"));
        assert!(!valid_session("--headless"));
        assert!(!valid_session("a b"));
    }

    #[test]
    fn only_a_connected_snapshot_counts() {
        assert!(connected(
            r#"{"event":"connection-snapshot","connection":{"state":"connected"},"local_socket":"/x"}"#
        ));
        assert!(!connected(r#"{"event":"connection-snapshot","connection":{"state":"connecting"}}"#));
        assert!(!connected("not json"));
    }
}
