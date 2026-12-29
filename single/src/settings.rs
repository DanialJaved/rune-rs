use super::*;
fn control(_response: Response, _key: &'static str) {
    #[cfg(any(test, debug_assertions))]
    _response
        .ctx
        .data_mut(|d| d.insert_temp(Id::unique(("preferences", _key)), _response.rect.center()));
}
use document::{Kind, Paint};
const TOOLS: [Kind; 4] = [Kind::Ink, Kind::Highlight, Kind::Underline, Kind::Strike];
const COLORS: [u32; 18] = [
    0x000000, 0x5A5A5A, 0x9A9A9A, 0xFFFFFF, 0x8E1B4B, 0xE22222, 0xF5761A, 0xF5A623, 0xFFD200,
    0xEEF23C, 0x7ED321, 0x1E9E4A, 0x12A594, 0x1BA1E2, 0x2266DD, 0x5B2FD1, 0x9B51E0, 0xC86DD7,
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Settings {
    pub text: document::BoxStyle,
    paints: [Paint; 4],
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
            text: Default::default(),
            paints: TOOLS.map(|k| Paint {
                rgb: match k {
                    Kind::Highlight => [255, 210, 0],
                    Kind::Strike => [226, 34, 34],
                    _ => [34, 102, 221],
                },
                opacity: if k == Kind::Highlight { 45 } else { 100 },
                width: 2.,
            }),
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
    fn style_panel(&mut self, ui: &mut Ui, index: &mut usize, save: &mut bool, cancel: &mut bool) {
        ui.set_width(320.);
        ui.heading("Annotation styles");
        ui.label("Applies to new marks");
        ui.horizontal(|ui| {
            for (i, k) in TOOLS.iter().enumerate() {
                ui.selectable_value(index, i, k.label());
            }
        });
        let paint = &mut self.paints[*index];
        ui.separator();
        for row in COLORS.chunks(6) {
            ui.horizontal(|ui| {
                for &hex in row {
                    let [_, r, g, b] = hex.to_be_bytes();
                    let selected = paint.rgb == [r, g, b];
                    let button = Button::new("").fill(Color32::from_rgb(r, g, b));
                    let response = ui
                        .add_sized([44., 28.], button)
                        .on_hover_text(format!("#{hex:06X}"));
                    if selected {
                        let center = response.rect.center();
                        ui.painter().circle_filled(center, 6., Color32::WHITE);
                        ui.painter().circle_filled(center, 4., Color32::BLACK);
                    }
                    if response.clicked() {
                        paint.rgb = [r, g, b];
                    }
                }
            });
        }
        ui.add(
            Slider::new(&mut paint.opacity, 10..=100)
                .step_by(5.)
                .suffix("%")
                .text("Opacity"),
        );
        if *index == 0 {
            ui.add(
                Slider::new(&mut paint.width, 1.0..=12.0)
                    .step_by(0.5)
                    .suffix(" pt")
                    .text("Width"),
            );
        }
        ui.separator();
        ui.horizontal(|ui| {
            *save = ui.button("Save").clicked();
            *cancel = ui.button("Cancel").clicked();
            if ui.button("Reset tool").clicked() {
                *paint = Settings::default().paints[*index];
            }
        });
    }

    pub fn paint(self, kind: Kind) -> Paint {
        self.paints[TOOLS.iter().position(|k| *k == kind).expect("drawing tool")]
    }
    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key {
                "text" => s.text = document::BoxStyle::decode(value).unwrap_or_default(),
                "paint" => {
                    let parts = value
                        .split(',')
                        .map(str::parse::<u8>)
                        .collect::<Result<Vec<_>, _>>();
                    if let Ok(v) = parts
                        && let [i, r, g, b, opacity, width] = v[..]
                        && let Some(p) = s.paints.get_mut(i as usize)
                        && (10..=100).contains(&opacity)
                        && (2..=24).contains(&width)
                    {
                        *p = Paint {
                            rgb: [r, g, b],
                            opacity,
                            width: width as f32 / 2.,
                        };
                    }
                }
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
        let mut text = format!(
            "theme={:?}\nsidebar={}\nselect={}\nvim={}\nawake={}\npreviews={}\nrestore={}\n",
            self.theme,
            self.sidebar,
            self.select,
            self.vim,
            self.awake,
            self.previews,
            self.restore
        );
        text.push_str(&format!("text={}\n", self.text.encode()));
        for (i, p) in self.paints.iter().enumerate() {
            let [r, g, b] = p.rgb;
            text.push_str(&format!(
                "paint={i},{r},{g},{b},{},{}\n",
                p.opacity,
                (p.width * 2.) as u8
            ));
        }
        text
    }
}

fn preferences(ui: &mut Ui, ctx: &Context, s: &mut Settings, save: &mut bool, cancel: &mut bool) {
    let t = Palette::new(ui.visuals().dark_mode);
    ui.set_width((ctx.content_rect().width() - 56.).min(408.));
    ui.spacing_mut().item_spacing.y = 7.;
    ui.spacing_mut().button_padding = vec2(10., 4.);
    ui.horizontal(|ui| {
        ui.heading("Preferences");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.weak("Rune RS Beta");
        });
    });
    let group = |ui: &mut Ui, title: &str, body: &mut dyn FnMut(&mut Ui)| {
        Frame::new()
            .fill(t.paper)
            .stroke(Stroke::new(1., t.edge))
            .corner_radius(8)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).strong().color(t.accent));
                body(ui);
            });
    };
    ScrollArea::vertical()
        .max_height((ctx.content_rect().height() - 138.).max(96.))
        .show(ui, |ui| {
            group(ui, "Appearance", &mut |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Theme");
                    for (value, label) in [
                        (ThemePreference::System, "System"),
                        (ThemePreference::Light, "Light"),
                        (ThemePreference::Dark, "Dark"),
                    ] {
                        control(ui.selectable_value(&mut s.theme, value, label), label);
                    }
                });
            });
            group(ui, "Reading", &mut |ui| {
                ui.checkbox(&mut s.sidebar, "Show sidebar when opening a PDF");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Default tool");
                    ui.radio_value(&mut s.select, false, "Hand");
                    ui.radio_value(&mut s.select, true, "Select text");
                });
                ui.checkbox(&mut s.awake, "Keep the screen awake while reading");
                control(ui.checkbox(&mut s.vim, "Keyboard navigation"), "vim");
                ui.small("J / K scroll   ·   H / L pan   ·   gg / G first or last page");
                ui.small("N / P turn pages   ·   N / Shift+N step through matches");
            });
            group(ui, "Startup and recent files", &mut |ui| {
                control(
                    ui.checkbox(&mut s.restore, "Reopen the last session at startup"),
                    "restore",
                );
                control(
                    ui.checkbox(&mut s.previews, "Show first-page previews in recent files"),
                    "previews",
                );
            });
        });
    ui.horizontal_wrapped(|ui| {
        let apply = ui.button("Save");
        *save = apply.clicked();
        control(apply, "save");
        *cancel = ui.button("Cancel").clicked();
        if ui.button("Restore defaults").clicked() {
            *s = Settings::default();
        }
    });
}

impl Shell {
    pub(super) fn remember_text(&mut self, mut style: document::BoxStyle) {
        style.width = 0;
        if self.settings.text != style {
            self.settings.text = style;
            if let Some(root) = &self.state_root
                && state::write(&root.join("settings"), &self.settings.encode()).is_err()
            {
                self.notice = Some("Text preferences saved for this window only.".into());
            }
        }
    }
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
            if self.dialog == Some(Action::Styles) {
                s.style_panel(ui, &mut self.style_index, &mut save, &mut cancel);
                return;
            }
            preferences(ui, ctx, &mut s, &mut save, &mut cancel);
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
        ..Settings::default()
    };
    assert_eq!(Settings::parse(&s.encode()), s);
    assert_eq!(
        Settings::parse("theme=unknown\nvim=oops\nawake=1"),
        Settings::default()
    );
}
