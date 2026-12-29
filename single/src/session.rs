//! Each window holds a shared lock on a small file containing its recent ID.
//! A crash releases the lock too. Only the first live window may auto-restore.
use super::*;
use std::{
    fs::{self, File, TryLockError},
    io::{self, Seek, Write},
    path::Path,
};

pub(super) struct Session {
    dir: PathBuf,
    marker: File,
}

fn gate(dir: &Path) -> io::Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("gate"))?;
    file.lock()?;
    Ok(file)
}

// Under the gate, inspect other windows without waiting for them to exit.
fn active(dir: &Path) -> io::Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "window")
            || !path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.split_once('-'))
                .is_some_and(|(pid, stamp)| {
                    pid.parse::<u32>().is_ok() && stamp.parse::<u128>().is_ok()
                })
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let file = File::open(&path)?;
        match file.try_lock() {
            Ok(()) => {
                drop(file);
                let _ = fs::remove_file(path);
            }
            Err(TryLockError::WouldBlock) => ids.push(fs::read_to_string(path)?),
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
    Ok(ids)
}

impl Session {
    pub(super) fn join(root: &Path) -> io::Result<(Self, bool)> {
        let dir = root.join("session");
        fs::create_dir_all(&dir)?;
        let _gate = gate(&dir)?;
        let first = active(&dir)?.is_empty();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let marker = File::create_new(dir.join(format!("{}-{stamp}.window", std::process::id())))?;
        marker.lock_shared()?;
        Ok((Self { dir, marker }, first))
    }

    pub fn register(&self, entry: &Path) -> io::Result<()> {
        let _gate = gate(&self.dir)?;
        let name = entry
            .file_name()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_string_lossy();
        // A shared Windows lock permits reads only. The gate excludes new
        // joiners and registrations while updating this window's ID.
        self.marker.unlock()?;
        let result = self
            .marker
            .set_len(0)
            .and_then(|_| (&self.marker).rewind())
            .and_then(|_| (&self.marker).write_all(name.as_bytes()));
        self.marker.lock_shared()?;
        result?;
        let ids = active(&self.dir)?;
        state::write(&self.dir.join("snapshot"), &ids.join("\n"))
    }

    fn restore(&self, root: &Path, recent: &[PathBuf]) -> Vec<PathBuf> {
        let ids = fs::read_to_string(self.dir.join("snapshot")).unwrap_or_default();
        // Resolve IDs only through existing validated recent entries. This
        // also deduplicates windows and honours removal from the home screen.
        recent
            .iter()
            .filter(|path| {
                let entry = recent::entry(root, path);
                ids.lines()
                    .any(|id| entry.file_name() == Some(std::ffi::OsStr::new(id)))
                    && path.is_file()
            })
            .cloned()
            .collect()
    }
}

impl Shell {
    pub(super) fn start_session(&mut self, mut args: Vec<PathBuf>) -> Vec<PathBuf> {
        let blank = args.len() == 1 && args[0] == Path::new("--new-window");
        if blank {
            args.clear();
        }
        if let Some(root) = &self.state_root {
            match Session::join(root) {
                Ok((session, first)) => {
                    if first && !blank && args.is_empty() && self.settings.restore {
                        args = session.restore(root, &self.recent);
                    }
                    self.session = Some(session);
                }
                Err(e) => self.notice = Some(format!("Session restore is unavailable. {e}")),
            }
        }
        args
    }
}
