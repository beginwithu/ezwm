//! Lightweight single-threaded Unix socket IPC for querying live `ezwm` state
//! (such as `ezwm monitors`) directly from `calloop` with zero extra threads.

use std::{
    ffi::OsStr,
    fs, io,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    time::Duration,
};

use smithay::reexports::calloop::{
    generic::Generic, EventSource, Interest, Mode, Poll, PostAction, Readiness, Token, TokenFactory,
};
use tracing::{debug, warn};

use crate::{
    monitors::{format_human, format_json},
    state::EzwmState,
};

pub fn ipc_socket_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn ipc_socket_path(wayland_socket_name: &OsStr) -> PathBuf {
    let sock = wayland_socket_name.to_string_lossy();
    ipc_socket_dir().join(format!("ezwm-{sock}.sock"))
}

pub struct IpcServer {
    path: PathBuf,
    source: Generic<UnixListener>,
}

impl IpcServer {
    pub fn bind(wayland_socket_name: &OsStr) -> io::Result<Self> {
        Self::bind_at(ipc_socket_path(wayland_socket_name))
    }

    pub fn bind_at(path: PathBuf) -> io::Result<Self> {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        debug!(path = %path.display(), "listening on ezwm IPC socket");
        Ok(Self {
            path,
            source: Generic::new(listener, Interest::READ, Mode::Level),
        })
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl EventSource for IpcServer {
    type Event = UnixStream;
    type Metadata = ();
    type Ret = ();
    type Error = io::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        mut callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        self.source.process_events(readiness, token, |_, listener| {
            loop {
                match listener.accept() {
                    Ok((stream, _)) => callback(stream, &mut ()),
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                    Err(err) => {
                        warn!(?err, "IPC accept error");
                        break;
                    }
                }
            }
            Ok(PostAction::Continue)
        })
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.register(poll, token_factory)
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> smithay::reexports::calloop::Result<()> {
        self.source.reregister(poll, token_factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.source.unregister(poll)
    }
}

pub fn handle_client(mut stream: UnixStream, state: &EzwmState) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));

    let mut line = String::new();
    let mut reader = BufReader::new(&stream);
    if reader.read_line(&mut line).is_err() {
        return;
    }

    let response = dispatch_command(line.trim(), state);
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

pub fn dispatch_command(cmd: &str, state: &EzwmState) -> String {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts.first().copied() {
        Some("monitors") => {
            let json = parts.contains(&"--json");
            let show_all = parts.contains(&"--all");
            let infos = state.collect_monitor_infos();
            if json {
                format_json(&infos, "ipc")
            } else {
                format_human(&infos, "ipc", show_all)
            }
        }
        _ => format!("error: unknown IPC command '{cmd}'\n"),
    }
}

/// Attempts to query a running `ezwm` instance over its IPC socket.
pub fn query_live_ipc(cmd: &str) -> Option<String> {
    if let Some(wd) = std::env::var_os("WAYLAND_DISPLAY") {
        let candidate = ipc_socket_path(&wd);
        if let Some(resp) = query_socket(&candidate, cmd) {
            return Some(resp);
        }
    }

    // Fallback: if a live `ezwm-*.sock` exists in runtime dir, try connecting to it.
    let dir = ipc_socket_dir();
    let entries = fs::read_dir(&dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(s) = name.to_str() else {
            continue;
        };
        if s.starts_with("ezwm-") && s.ends_with(".sock") {
            if let Some(resp) = query_socket(&entry.path(), cmd) {
                return Some(resp);
            }
        }
    }

    None
}

pub fn query_socket(path: &Path, cmd: &str) -> Option<String> {
    let mut stream = UnixStream::connect(path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));

    stream.write_all(cmd.as_bytes()).ok()?;
    stream.write_all(b"\n").ok()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);

    let mut buf = String::new();
    stream.read_to_string(&mut buf).ok()?;
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::{
        output::{Mode as OutputMode, Output, PhysicalProperties, Subpixel},
        reexports::{calloop::EventLoop, wayland_server::Display},
    };
    use std::ffi::OsString;

    #[test]
    fn ipc_server_serves_monitors_human_and_json() {
        let sock_path = std::env::temp_dir().join(format!(
            "ezwm-ipc-test-{}.sock",
            std::process::id()
        ));
        let server = IpcServer::bind_at(sock_path.clone()).unwrap();
        assert_eq!(server.path(), sock_path.as_path());

        let mut event_loop: EventLoop<EzwmState> = EventLoop::try_new().unwrap();
        let display: Display<EzwmState> = Display::new().unwrap();
        let cfg = crate::config::parse_toml_str(crate::config::DEFAULT_CONFIG_TOML).unwrap();
        let mut state = EzwmState::new(
            display.handle(),
            event_loop.get_signal(),
            OsString::from("wayland-ipc-test"),
            cfg,
            None,
            "HDMI-A-1".to_string(),
            false,
        );

        let output = Output::new(
            "HDMI-A-1".to_string(),
            PhysicalProperties {
                size: (527, 296).into(),
                subpixel: Subpixel::Unknown,
                make: "ezwm".into(),
                model: "HDMI-A-1".into(),
            },
        );
        output.change_current_state(
            Some(OutputMode {
                size: (1920, 1080).into(),
                refresh: 100_000,
            }),
            None,
            None,
            Some((0, 0).into()),
        );
        state.add_output(output, (0, 0).into());
        state.set_output_modes(
            "HDMI-A-1",
            vec![crate::monitors::ModeInfo {
                width: 1920,
                height: 1080,
                refresh_hz: 100.0,
                preferred: true,
            }],
        );

        event_loop
            .handle()
            .insert_source(server, |stream, _, state| {
                handle_client(stream, state);
            })
            .unwrap();

        let p1 = sock_path.clone();
        let client_thread = std::thread::spawn(move || {
            let human = query_socket(&p1, "monitors").unwrap();
            let json = query_socket(&p1, "monitors --json").unwrap();
            (human, json)
        });

        let start = std::time::Instant::now();
        while !client_thread.is_finished() && start.elapsed() < Duration::from_secs(2) {
            event_loop
                .dispatch(Some(Duration::from_millis(10)), &mut state)
                .unwrap();
        }

        let (human, json) = client_thread.join().unwrap();
        assert!(human.contains("Available Monitors (source: ipc):"));
        assert!(human.contains("HDMI-A-1 [connected]"));
        assert!(human.contains("1920x1080@100"));
        assert!(json.contains("\"source\":\"ipc\""));
        assert!(json.contains("\"name\":\"HDMI-A-1\""));
    }
}
