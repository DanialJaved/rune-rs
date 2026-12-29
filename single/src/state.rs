//! Private reader state, separate from documents and the WinUI app.
use super::*;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

pub fn native_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("RuneRS"))
}

// Stable case-insensitive Windows path key. No full paths in bookmark files.
pub fn document_dir(root: &Path, path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let key = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
    root.join("documents").join(format!("{key:016x}"))
}

// Replace only Rune-owned state, never a document. Keep partial writes private.
pub fn write(path: &Path, data: &str) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file
        .write_all(data.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    Ok(())
}

pub fn bookmarks(dir: &Path, count: i32) -> io::Result<BTreeMap<i32, String>> {
    let mut entries = BTreeMap::new();
    let files = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(entries),
        other => other?,
    };
    for entry in files {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "mark") {
            continue;
        }
        let Some(n) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<i32>().ok())
        else {
            continue;
        };
        if (0..count).contains(&n)
            && entry.file_type()?.is_file()
            && entry.metadata()?.len() <= 1024
        {
            entries.insert(n, fs::read_to_string(path)?);
        }
    }
    Ok(entries)
}

impl Shell {
    pub(super) fn restore_bookmarks(&mut self) {
        self.side.bookmarks.clear();
        if let (Some(root), Some(path)) = (&self.state_root, &self.path) {
            match bookmarks(&document_dir(root, path), self.count) {
                Ok(entries) => self.side.bookmarks = entries,
                Err(e) => self.notice = Some(format!("Could not load bookmarks. {e}")),
            }
        }
    }
    pub(super) fn set_bookmark(&mut self, n: i32, name: Option<String>) {
        if !(0..self.count).contains(&n) {
            return;
        }
        if let (Some(root), Some(path)) = (&self.state_root, &self.path)
            && self.editor.source_page(n) >= 0
        {
            let file =
                document_dir(root, path).join(format!("{}.mark", self.editor.source_page(n)));
            let result = match &name {
                Some(text) => write(&file, text),
                None => match fs::remove_file(file) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                    result => result,
                },
            };
            if let Err(e) = result {
                self.notice = Some(format!("Could not save this bookmark change. {e}"));
                return;
            }
        }
        if let Some(text) = name {
            self.side.bookmarks.insert(n, text);
        } else {
            self.side.bookmarks.remove(&n);
        }
    }

    pub(super) fn bookmark_dialog(&mut self, ctx: &Context) {
        let Some((page, text)) = &mut self.rename else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        Modal::new(Id::unique("rename bookmark")).show(ctx, |ui| {
            ui.heading(format!("Rename bookmark on page {}", *page + 1));
            let field = ui.add(
                TextEdit::singleline(text)
                    .char_limit(180)
                    .desired_width(315.)
                    .hint_text("Bookmark name"),
            );
            field.request_focus();
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                cancel = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            });
        });
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Paste(_) | Event::Cut
                )
            })
        });
        if save || cancel {
            let (page, text) = self.rename.take().unwrap();
            if save && !cancel {
                self.set_bookmark(page, Some(text.trim().to_owned()));
            }
        }
    }
}
