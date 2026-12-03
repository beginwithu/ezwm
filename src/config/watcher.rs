//! Zero-polling Linux `inotify` config watcher integrated directly into `calloop`.
//!
//! Watches parent directories of `ezwm.lua` and all `include`d files so atomic
//! rename saves (vim, neovim, nano, vscode) reliably trigger hot-reload.

use std::{
    collections::{HashMap, HashSet},
    ffi::{CStr, CString, OsStr},
    io,
    os::unix::{
        ffi::OsStrExt,
        io::{AsRawFd, FromRawFd, OwnedFd},
    },
    path::{Path, PathBuf},
};

use smithay::reexports::calloop::{
    generic::Generic, EventSource, Interest, Mode, Poll, PostAction, Readiness, Token, TokenFactory,
};
use tracing::{debug, warn};

const WATCH_MASK: u32 =
    libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_MODIFY;

pub struct ConfigWatcher {
    raw_fd: i32,
    source: Generic<OwnedFd>,
    watched_dirs: HashMap<i32, HashSet<Vec<u8>>>,
}

impl ConfigWatcher {
    pub fn new(files: &[PathBuf]) -> io::Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        let raw_fd = owned.as_raw_fd();
        let mut watcher = Self {
            raw_fd,
            source: Generic::new(owned, Interest::READ, Mode::Level),
            watched_dirs: HashMap::new(),
        };
        watcher.update_watches(files);
        Ok(watcher)
    }

    pub fn update_watches(&mut self, files: &[PathBuf]) {
        let raw_fd = self.raw_fd;
        for &wd in self.watched_dirs.keys() {
            unsafe {
                libc::inotify_rm_watch(raw_fd, wd);
            }
        }
        self.watched_dirs.clear();

        let mut dir_map: HashMap<PathBuf, HashSet<Vec<u8>>> = HashMap::new();
        let mut insert_file = |file: &Path| {
            let Some(name) = file.file_name() else {
                return;
            };
            let dir = file
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf();
            dir_map
                .entry(dir)
                .or_default()
                .insert(name.as_bytes().to_vec());
        };
        for file in files {
            insert_file(file);
            if let Ok(canon) = file.canonicalize() {
                if canon != *file {
                    insert_file(&canon);
                }
            }
        }

        for (dir, names) in dir_map {
            if !dir.exists() {
                continue;
            }
            let Ok(c_dir) = CString::new(dir.as_os_str().as_bytes()) else {
                continue;
            };
            let wd = unsafe { libc::inotify_add_watch(raw_fd, c_dir.as_ptr(), WATCH_MASK) };
            if wd < 0 {
                warn!(
                    dir = %dir.display(),
                    err = %io::Error::last_os_error(),
                    "failed to add inotify watch"
                );
                continue;
            }
            debug!(dir = %dir.display(), files = names.len(), "watching config directory");
            self.watched_dirs.insert(wd, names);
        }
    }

    fn drain_matching_events(&self) -> io::Result<bool> {
        #[repr(align(8))]
        struct AlignedBuf([u8; 4096]);

        let raw_fd = self.raw_fd;
        let mut buf = AlignedBuf([0u8; 4096]);
        let mut matched = false;

        loop {
            let n = unsafe { libc::read(raw_fd, buf.0.as_mut_ptr().cast(), buf.0.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::WouldBlock {
                    break;
                }
                return Err(err);
            }
            if n == 0 {
                break;
            }

            let mut offset = 0usize;
            let total = n as usize;
            let header_size = std::mem::size_of::<libc::inotify_event>();

            while offset + header_size <= total {
                let ev = unsafe {
                    std::ptr::read_unaligned(
                        buf.0.as_ptr().add(offset).cast::<libc::inotify_event>(),
                    )
                };
                let name_len = ev.len as usize;
                let next_offset = offset + header_size + name_len;
                if next_offset > total {
                    break;
                }

                if name_len > 0 {
                    if let Some(names) = self.watched_dirs.get(&ev.wd) {
                        let name_slice = &buf.0[offset + header_size..next_offset];
                        let bytes = match CStr::from_bytes_until_nul(name_slice) {
                            Ok(cstr) => OsStr::from_bytes(cstr.to_bytes()).as_bytes(),
                            Err(_) => name_slice,
                        };
                        if names.contains(bytes) {
                            matched = true;
                        }
                    }
                }

                offset = next_offset;
            }
        }

        Ok(matched)
    }
}

impl EventSource for ConfigWatcher {
    type Event = ();
    type Metadata = ();
    type Ret = ();
    type Error = io::Error;

    fn process_events<F>(
        &mut self,
        _readiness: Readiness,
        _token: Token,
        mut callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        if self.drain_matching_events()? {
            callback((), &mut ());
        }
        Ok(PostAction::Continue)
    }

    fn register(&mut self, poll: &mut Poll, token_factory: &mut TokenFactory) -> smithay::reexports::calloop::Result<()> {
        self.source.register(poll, token_factory)
    }

    fn reregister(&mut self, poll: &mut Poll, token_factory: &mut TokenFactory) -> smithay::reexports::calloop::Result<()> {
        self.source.reregister(poll, token_factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> smithay::reexports::calloop::Result<()> {
        self.source.unregister(poll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ezwm_watcher_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_direct_write_and_atomic_rename_saves() {
        let dir = unique_temp_dir("saves");
        let cfg = dir.join("ezwm.lua");
        fs::write(&cfg, "return { include = {} }\n").unwrap();

        let watcher = ConfigWatcher::new(std::slice::from_ref(&cfg)).unwrap();

        // Unrelated sibling file should not trigger reload.
        fs::write(dir.join("other.lua"), "return {}\n").unwrap();
        assert!(!watcher.drain_matching_events().unwrap());

        // Direct in-place write should trigger reload.
        fs::write(&cfg, "return { general = { gaps_in = 8 } }\n").unwrap();
        assert!(watcher.drain_matching_events().unwrap());

        // Atomic temp-file rename (vim/nano/vscode save style) should trigger reload.
        let tmp = dir.join(".ezwm.lua.tmp");
        fs::write(&tmp, "return { general = { gaps_in = 12 } }\n").unwrap();
        fs::rename(&tmp, &cfg).unwrap();
        assert!(watcher.drain_matching_events().unwrap());

        let _ = fs::remove_dir_all(&dir);
    }
}
