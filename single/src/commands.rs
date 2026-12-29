use super::*;
use Action::*;
use document::Kind;
use editor::Tool;

#[derive(Default)]
pub(super) struct PaletteState {
    query: String,
    index: usize,
}

impl Shell {
    fn available(&self) -> Vec<(&'static str, &'static str, Action)> {
        let mut items = vec![
            ("Open PDF…", "Ctrl+O", Open),
            ("New window", "Ctrl+N", New),
            ("Full screen", "F11", Fullscreen),
            ("Keyboard shortcuts", "F1", Help),
            ("Annotation styles…", "", Styles),
            ("Settings…", "Ctrl+,", Settings),
            ("About Rune", "", About),
        ];
        if self.count > 0 && self.error.is_none() {
            items.extend([
                ("Find text", "Ctrl+F", Find),
                ("Go to page…", "Ctrl+G", Go),
                ("First page", "Home", Jump(0)),
                ("Last page", "End", Jump(self.count - 1)),
                ("Toggle bookmark", "Ctrl+B", Bookmark),
                ("Toggle sidebar", "F9", Sidebar),
                ("Document properties", "Ctrl+D", Properties),
                ("Toggle night mode", "Ctrl+I", Night),
                ("Toggle continuous scrolling", "Ctrl+1", ToggleLayout),
                ("Toggle facing pages", "Ctrl+3", Facing),
                ("Toggle separate cover", "Ctrl+4", Cover),
                ("Fit page", "Ctrl+0", FitPage),
                ("Fit width", "Ctrl+2", FitWidth),
                ("Actual size", "Ctrl+Shift+1", Preset(100)),
                ("Automatic zoom", "", AutoZoom),
                ("Zoom in", "Ctrl++", ZoomIn),
                ("Zoom out", "Ctrl+-", ZoomOut),
                ("Rotate right", "Ctrl+R", Right),
                ("Rotate left", "Ctrl+Shift+R", Left),
                ("Select page text", "Ctrl+A", SelectPage),
            ]);
            for (name, key, id, enabled) in [
                (
                    "Next page",
                    "",
                    Jump(self.page + 1),
                    self.page + 1 < self.count,
                ),
                ("Previous page", "", Jump(self.page - 1), self.page > 0),
                ("Back", "Alt+Left", Back, !self.history.back.is_empty()),
                (
                    "Forward",
                    "Alt+Right",
                    Forward,
                    !self.history.forward.is_empty(),
                ),
                ("Undo", "Ctrl+Z", Undo, self.editor.can_undo()),
                (
                    "Rename bookmark",
                    "F2",
                    Rename,
                    self.side.bookmarks.contains_key(&self.page),
                ),
                ("Redo", "Ctrl+Y", Redo, self.editor.can_redo()),
                ("Delete annotation", "Del", Delete, self.editor.deletable()),
            ] {
                if enabled {
                    items.push((name, key, id));
                }
            }
            if !self.editor.busy() {
                items.extend([
                    ("Save as…", "Ctrl+Shift+S", Save),
                    ("Export page as PNG…", "Ctrl+Shift+E", Export),
                    ("Extract pages to PDF…", "", Extract),
                    ("Insert blank page after current page", "", Blank),
                    ("Presentation", "Ctrl+L", Present),
                    ("Select text", "Alt+V", Select),
                    ("Read", "Esc", ToolMode(Tool::Read)),
                    ("Select annotation", "", ToolMode(Tool::Inspect)),
                    ("Eraser tool", "", ToolMode(Tool::Erase)),
                    ("Highlight", "Ctrl+H", ToolMode(Tool::Draw(Kind::Highlight))),
                    ("Underline", "Ctrl+U", ToolMode(Tool::Draw(Kind::Underline))),
                    (
                        "Strikeout",
                        "Ctrl+Shift+X",
                        ToolMode(Tool::Draw(Kind::Strike)),
                    ),
                    ("Draw with pen", "Ctrl+E", ToolMode(Tool::Draw(Kind::Ink))),
                    (
                        "Insert PNG picture",
                        "",
                        ToolMode(Tool::Draw(Kind::Picture)),
                    ),
                    ("Signature", "", Signature),
                    ("Text box", "Ctrl+7", ToolMode(Tool::Draw(Kind::Text))),
                    ("Sticky note", "Ctrl+6", ToolMode(Tool::Draw(Kind::Note))),
                ]);
            }
        }
        items.push(("Close window", "Ctrl+W", Close));
        if !self.recent.is_empty() {
            items.push(("Reopen closed PDF", "Ctrl+Shift+T", Reopen));
        }
        items
    }

    pub(super) fn command_palette(&mut self, ctx: &Context) -> Option<Action> {
        let items = self.available();
        let state = self.palette.as_mut()?;
        let mut selected = None;
        let mut cancel = false;
        let shown = Modal::new(Id::unique("command palette")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).min(480.));
            let field = ui.add(
                TextEdit::singleline(&mut state.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Find a command or enter a page number"),
            );
            field.request_focus();
            let term = state.query.trim().to_lowercase();
            let mut rows: Vec<_> = items
                .into_iter()
                .filter(|(name, key, _)| {
                    let words = format!("{name} {key}").to_lowercase();
                    term.split_whitespace().all(|word| words.contains(word))
                })
                .collect();
            let recent = self
                .recent
                .iter()
                .map(|p| {
                    format!(
                        "Open recent  ·  {}",
                        p.file_name().unwrap_or_default().to_string_lossy()
                    )
                })
                .collect::<Vec<_>>();
            for (i, name) in recent.iter().enumerate() {
                if name.to_lowercase().contains(&term) {
                    rows.push((name.as_str(), "", Recent(i)));
                }
            }
            let jump;
            if !term.is_empty() && term.bytes().all(|b| b.is_ascii_digit()) {
                rows.clear();
                if let Ok(n) = term.parse::<i32>()
                    && (1..=self.count).contains(&n)
                {
                    jump = format!("Go to page {n}");
                    rows.insert(0, (&jump, "Enter", Jump(n - 1)));
                }
            }
            let keys = |k| ui.input(|i| i.key_pressed(k));
            let len = rows.len().max(1);
            if field.changed() {
                state.index = 0;
            }
            state.index = state.index.min(len - 1);
            if keys(Key::ArrowDown) {
                state.index = (state.index + 1) % len;
            }
            if keys(Key::ArrowUp) {
                state.index = (state.index + len - 1) % len;
            }
            let follow = field.changed() || keys(Key::ArrowDown) || keys(Key::ArrowUp);
            cancel = keys(Key::Escape);
            if keys(Key::Enter) {
                selected = rows.get(state.index).map(|r| r.2);
            }
            ui.separator();
            if rows.is_empty() {
                ui.label("No matching commands");
            }
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(
                    (ctx.content_rect().height() - 138.)
                        .min(328.)
                        .min((len as f32 * 33.).max(42.)),
                )
                .show(ui, |ui| {
                    for (n, (label, key, action)) in rows.into_iter().enumerate() {
                        let active = n == state.index;
                        let button = Button::new(label)
                            .shortcut_text(key)
                            .selected(active)
                            .min_size(vec2(ui.available_width(), 29.));
                        let response = ui.add(button);
                        if active && follow {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            selected = Some(action);
                        }
                    }
                });
            ui.separator();
            ui.weak("Up / Down  Navigate      Enter  Run      Esc  Cancel");
        });
        if cancel || shown.backdrop_response.clicked() || selected.is_some() {
            self.palette = None;
            ctx.request_repaint();
        }
        // The chord or navigation belongs to the palette, including on exit.
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)
                )
            })
        });
        selected
    }
}
