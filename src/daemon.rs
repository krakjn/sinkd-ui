//! Talks to the installed `sinkd` binary and its control socket. The window does not link Zenoh.

use std::io::{BufRead, Write};

use iced::futures::SinkExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

pub fn running() -> bool {
    UnixStream::connect(socket_path()).is_ok()
}

pub fn stop() -> Result<(), String> {
    let mut stream = UnixStream::connect(socket_path()).map_err(|e| format!("stop: {e}"))?;
    stream.write_all(b"stop\n").map_err(|e| e.to_string())
}

pub fn start() -> Result<(), String> {
    if running() {
        return Ok(());
    }
    let mut cmd = Command::new("sinkd");
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // setsid so closing this window does not hang up the client.
    unsafe {
        cmd.pre_exec(|| {
            if setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let log = log_file();
    let _ = std::fs::create_dir_all(log.parent().unwrap());
    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
    {
        cmd.stderr(Stdio::from(file));
    }
    let child = cmd.spawn().map_err(|e| format!("sinkd: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait_with_output();
    });
    // Give a crash a moment to land in the log, then surface its last line.
    std::thread::sleep(Duration::from_secs(3));
    if running() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    Err(text
        .lines()
        .rev()
        .find(|line| line.contains("sinkd:"))
        .unwrap_or("sinkd exited at startup")
        .to_string())
}

fn log_file() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".local/state"))
                .unwrap_or_else(std::env::temp_dir)
        });
    base.join("sinkd-ui").join("sinkd.log")
}

pub fn open_path(path: &str) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{program}: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetUpdate {
    Progress { bytes: u64, total: u64 },
    Done { files: u64, bytes: u64 },
}

/// `sinkd get`. Yields progress lines, then ends. The last item is [`GetUpdate::Done`] on success.
/// Copy one path and wait until it finishes. Preview uses this; downloads use [`get`].
pub fn get_wait(key: String, path: String, out: std::path::PathBuf) -> Result<(), String> {
    let (tx, _rx) = std::sync::mpsc::channel();
    pull(key, path, out, tx)
}

pub fn get(
    key: String,
    path: String,
    out: std::path::PathBuf,
) -> impl iced::futures::Stream<Item = Result<GetUpdate, String>> {
    iced::stream::try_channel(16, async move |mut sender| {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || pull(key, path, out, tx));
        loop {
            match rx.try_recv() {
                Ok(update) => sender
                    .send(update)
                    .await
                    .map_err(|_| "download closed".to_string())?,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if worker.is_finished() {
                        break;
                    }
                    // The worker thread owns the blocking read. This only waits for the next line.
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        match worker.join() {
            Ok(result) => result,
            Err(_) => Err("download stopped".into()),
        }
    })
}

fn pull(
    key: String,
    path: String,
    out: std::path::PathBuf,
    tx: std::sync::mpsc::Sender<GetUpdate>,
) -> Result<(), String> {
    let mut child = Command::new("sinkd")
        .args(["get", &key, &path, "--out"])
        .arg(&out)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sinkd: {e}"))?;
    let stdout = child.stdout.take().ok_or("sinkd: no output")?;
    for line in std::io::BufReader::new(stdout).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let mut fields = line.split('\t');
        match fields.next() {
            Some("progress") => {
                let bytes = fields.next().unwrap_or("0").parse().unwrap_or(0);
                let total = fields.next().unwrap_or("0").parse().unwrap_or(0);
                let _ = tx.send(GetUpdate::Progress { bytes, total });
            }
            Some("done") => {
                let files = fields.next().unwrap_or("0").parse().unwrap_or(0);
                let bytes = fields.next().unwrap_or("0").parse().unwrap_or(0);
                let _ = tx.send(GetUpdate::Done { files, bytes });
            }
            _ => {}
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let err = child
        .stderr
        .take()
        .map(|err| std::io::read_to_string(err).unwrap_or_default())
        .unwrap_or_default();
    Err(err
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("sinkd get failed")
        .trim()
        .to_string())
}

pub fn run<I, S>(args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let out = Command::new("sinkd")
        .args(args)
        .output()
        .map_err(|e| format!("sinkd: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err
        .lines()
        .rev()
        .find(|line| line.starts_with("sinkd:"))
        .map(|line| {
            let line = line.trim_start_matches("sinkd:").trim();
            if line.contains("Unable to connect") {
                "Hub is down".to_string()
            } else {
                line.to_string()
            }
        })
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| "sinkd failed".into()))
}

fn socket_path() -> PathBuf {
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    runtime.join("sinkd.sock")
}

extern "C" {
    fn setsid() -> i32;
}
