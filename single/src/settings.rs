use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Settings {
    theme: ThemePreference,
    pub sidebar: bool,
    pub select: bool,
    pub vim: bool,
    pub awake: bool,
    pub previews: bool,
    pub restore: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            sidebar: true,
            select: false,
            vim: true,
            awake: false,
            previews: true,
            restore: true,
        }
    }
}

impl Settings {
    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "theme" => {
                    s.theme = match value {
                        "Light" => ThemePreference::Light,
                        "Dark" => ThemePreference::Dark,
                        _ => ThemePreference::System,
                    }
                }
                "sidebar" => s.sidebar = value.parse().unwrap_or(s.sidebar),
                "select" => s.select = value.parse().unwrap_or(s.select),
                "vim" => s.vim = value.parse().unwrap_or(s.vim),
                "awake" => s.awake = value.parse().unwrap_or(s.awake),
                "previews" => s.previews = value.parse().unwrap_or(s.previews),
                "restore" => s.restore = value.parse().unwrap_or(s.restore),
                _ => {}
            }
        }
        s
    }

    fn encode(self) -> String {
        format!(
            "theme={:?}\nsidebar={}\nselect={}\nvim={}\nawake={}\npreviews={}\nrestore={}\n",
            self.theme,
            self.sidebar,
            self.select,
            self.vim,
            self.awake,
            self.previews,
            self.restore
        )
    }
}

impl Shell {
    pub(super) fn load_settings(&mut self, ctx: &Context) {
        if let Some(root) = &self.state_root
            && let Ok(text) = std::fs::read_to_string(root.join("settings"))
        {
            self.settings = Settings::parse(&text);
            ctx.set_theme(self.settings.theme);
        }
    }

    pub(super) fn settings_dialog(&mut self, ctx: &Context) {
        let Some(mut s) = self.draft else { return };
        let mut save = false;
        let mut cancel = false;
        Modal::new(Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(400.);
            ui.spacing_mut().item_spacing.y = 7.;
            ui.heading("Settings");
            ui.separator();
            ui.horizontal(|ui|{
                ui.label("Theme");
                for (value,label) in [(ThemePreference::System,"System"),(ThemePreference::Light,"Light"),(ThemePreference::Dark,"Dark")] {
                    ui.selectable_value(&mut s.theme, value,label);
                }
            });
            ui.checkbox(&mut s.vim, "Keyboard navigation");
            ui.label("j/k scroll · h/l pan · gg/G first/last · n/p next/previous page\nn and Shift+N move between active search matches");
            ui.checkbox(&mut s.awake, "Keep the screen awake while reading");
            ui.checkbox(&mut s.previews, "Show first-page previews in recent documents");
            ui.checkbox(&mut s.restore, "Reopen the last session at startup");
            ui.separator();
            ui.strong("When opening a document");
            ui.checkbox(&mut s.sidebar, "Show the sidebar");
            ui.horizontal(|ui| {
                ui.label("Reading tool");
                ui.radio_value(&mut s.select,false,"Hand");
                ui.radio_value(&mut s.select,true,"Select text");
            });
            ui.separator();
            ui.horizontal(|ui|{
                save = ui.button("Save").clicked();
                cancel = ui.button("Cancel").clicked();
                if ui.button("Restore defaults").clicked() { s = Settings::default(); }
            });
        });
        self.draft = Some(s);
        if save || cancel || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.dialog = None;
            self.draft = None;
            if save {
                if !s.previews {
                    self.previews.clear();
                }
                self.settings = s;
                ctx.set_theme(s.theme);
                if !self
                    .state_root
                    .as_ref()
                    .is_some_and(|root| state::write(&root.join("settings"), &s.encode()).is_ok())
                {
                    self.notice = Some(
                        "Settings applied to this window only. Could not save preferences.".into(),
                    );
                }
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn vim_keys(&mut self, ctx: &Context) {
        ctx.input(|i| {
            for event in &i.events {
                let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } = event
                else {
                    continue;
                };
                if modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd {
                    continue;
                }
                let shift = modifiers.shift;
                if *key != Key::G || shift {
                    self.last_g = None;
                }
                match key {
                    Key::J => self.scroll += 48.,
                    Key::K => self.scroll -= 48.,
                    Key::H => self.pan -= 48.,
                    Key::L => self.pan += 48.,
                    Key::N
                        if self.find.mode == Some(Action::Find)
                            && !self.find.results.is_empty() =>
                    {
                        self.find.step_hit(shift)
                    }
                    Key::N if !shift => self.page = self.spread.adjacent(self.page, self.count, 1),
                    Key::P => self.page = self.spread.adjacent(self.page, self.count, -1),
                    Key::G if shift => self.page = self.count - 1,
                    Key::G if !repeat => {
                        if self.last_g.is_some_and(|t| i.time - t < 0.5) {
                            self.page = 0;
                            self.last_g = None;
                        } else {
                            self.last_g = Some(i.time);
                        }
                    }
                    _ => {}
                }
            }
        })
    }
}

#[test]
fn preferences_round_trip() {
    let s = Settings {
        theme: ThemePreference::Light,
        sidebar: false,
        select: true,
        vim: false,
        awake: true,
        previews: false,
        restore: false,
    };
    assert_eq!(Settings::parse(&s.encode()), s);
    assert_eq!(
        Settings::parse("theme=unknown\nvim=oops\nawake=1"),
        Settings::default()
    );
}
