#![windows_subsystem = "windows"]
use document::{Job, Letter, Output};
use rune_single::document;
mod commands;
mod editor;
mod find;
mod layout;
mod portable;
mod presentation;
mod properties;
mod reading;
mod recent;
mod session;
mod settings;
struct Sheet {
    fields: Vec<document::Field>,
    links: Vec<document::Link>,
    marks: Vec<document::Mark>,
    texture: TextureHandle,
    letters: Vec<Letter>,
}
mod menus;
mod sidebar;
mod signature;
mod state;
use layout::{Fit, Spread};
use menus::Action;
use sidebar::Sidebar;
use std::process::Command;
mod window;
use document::{Reader, Request};
use eframe::egui::*;
use std::path::PathBuf;
use window::{BUTTON, HEIGHT};

fn main() -> eframe::Result {
    // Opt-in regression check for the local debug build. Never open user
    // arguments or native dialogs during a fixture-only run.
    #[cfg(debug_assertions)]
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--check-reader")])
    {
        std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).expect("Reader workspace");
        checks::reading_flow();
        return Ok(());
    }
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--check-beta")])
    {
        if let Err(error) = portable::check() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1024., 760.])
            .with_min_inner_size([520., 360.])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Rune RS Beta",
        opts,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            let owner = window::attach(cc);
            let mut shell = Shell::new(ctx.clone(), owner);
            shell.state_root = state::native_root();
            shell.load_settings(&ctx);
            shell.refresh_recent();
            let args = std::env::args_os().skip(1).map(PathBuf::from).collect();
            let paths = shell.start_session(args);
            shell.open_paths(paths);
            Ok(Box::new(shell))
        }),
    )
}
struct Shell {
    editor: editor::Editor,
    owner: Option<windows_sys::Win32::Foundation::HWND>,
    reader: Reader,
    path: Option<PathBuf>,
    page: i32,
    history: reading::History,
    state_root: Option<PathBuf>,
    session: Option<session::Session>,
    style_index: usize,
    settings: settings::Settings,
    draft: Option<settings::Settings>,
    last_g: Option<f64>,
    recent: Vec<PathBuf>,
    previews: std::collections::HashMap<PathBuf, Option<TextureHandle>>,
    resume: Option<f64>,
    rename: Option<(i32, String)>,
    palette: Option<commands::PaletteState>,
    link_page: Option<i32>,
    properties: Option<Result<document::Properties, &'static str>>,
    fullscreen: bool,
    presenting: bool,
    power: presentation::Power,
    count: i32,
    // Only pixels, never stale interactive fields, links or annotation metadata.
    frames: std::collections::HashMap<i32, TextureHandle>,
    fallback_draws: usize,
    pages: std::collections::HashMap<i32, Option<Sheet>>,
    sizes: Vec<[f32; 2]>,
    layout: layout::Layout,
    find: find::Find,
    error: Option<&'static str>,
    fit: Fit,
    single_page: bool,
    spread: Spread,
    night: bool,
    last_wheel: Option<f64>,
    scroll: f64,
    pan: f32,
    zoom: f32,
    rotation: i32,
    side: Sidebar,
    dialog: Option<Action>,
    notice: Option<String>,
}
fn label(p: &Painter, at: Pos2, s: &str, size: f32, c: Color32) {
    p.text(at, Align2::CENTER_CENTER, s, FontId::proportional(size), c);
}
fn button(ui: &mut Ui, rect: Rect, name: &str, fill: Color32) -> bool {
    let response = ui
        .interact(rect, ui.scope_id().with(name), Sense::click())
        .on_hover_text(name);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 5, fill);
    }
    response.clicked()
}
fn mark(p: &Painter, center: Pos2, size: f32) {
    let pt = |x: f32, y: f32| center + vec2(x, y) * size;
    p.rect_filled(
        Rect::from_center_size(center, Vec2::splat(size)),
        (size * 0.22) as u8,
        Color32::from_rgb(27, 110, 211),
    );
    let pen = Stroke::new(size * 0.078, Color32::WHITE);
    p.line_segment([pt(-0.15, 0.25), pt(-0.15, -0.25)], pen);
    p.add(Shape::line(
        vec![
            pt(-0.15, -0.25),
            pt(0.16, -0.10),
            pt(-0.15, 0.04),
            pt(0.17, 0.25),
        ],
        pen,
    ));
}

#[derive(Clone, Copy)]
struct Palette {
    paper: Color32,
    bg: Color32,
    fg: Color32,
    muted: Color32,
    hover: Color32,
    edge: Color32,
    accent: Color32,
    tint: Color32,
}
impl Palette {
    fn new(dark: bool) -> Self {
        let rgb = Color32::from_rgb;
        if dark {
            Self {
                paper: rgb(35, 36, 39),
                bg: rgb(24, 25, 27),
                fg: rgb(237, 238, 240),
                muted: rgb(167, 171, 180),
                hover: rgb(53, 55, 60),
                edge: rgb(56, 58, 63),
                accent: rgb(123, 181, 255),
                tint: rgb(44, 65, 90),
            }
        } else {
            Self {
                paper: rgb(252, 252, 253),
                bg: rgb(234, 236, 240),
                fg: rgb(32, 35, 41),
                muted: rgb(98, 104, 115),
                hover: rgb(232, 234, 238),
                edge: rgb(217, 220, 225),
                accent: rgb(20, 103, 198),
                tint: rgb(222, 236, 255),
            }
        }
    }
}

fn new_window(path: Option<&PathBuf>) -> std::io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    if let Some(file) = path {
        command.arg(file);
    } else {
        command.arg("--new-window");
    }
    command.spawn()?;
    Ok(())
}

#[cfg(any(test, debug_assertions))]
mod checks;
impl Shell {
    fn new(ctx: Context, owner: Option<windows_sys::Win32::Foundation::HWND>) -> Self {
        Self {
            owner,
            editor: Default::default(),
            reader: Reader::start(move || ctx.request_repaint()),
            path: None,
            page: 0,
            history: Default::default(),
            state_root: None,
            session: None,
            style_index: 0,
            settings: Default::default(),
            draft: None,
            last_g: None,
            recent: vec![],
            previews: Default::default(),
            resume: None,
            rename: None,
            palette: None,
            link_page: None,
            properties: None,
            fullscreen: false,
            presenting: false,
            power: Default::default(),
            count: 0,
            frames: Default::default(),
            fallback_draws: 0,
            pages: Default::default(),
            sizes: vec![],
            layout: Default::default(),
            find: Default::default(),
            error: None,
            fit: Fit::Page,
            single_page: false,
            spread: Spread::Single,
            night: false,
            last_wheel: None,
            scroll: 0.,
            side: Sidebar::default(),
            rotation: 0,
            zoom: 1.,
            pan: 0.,
            dialog: None,
            notice: None,
        }
    }
    // One PDF per process. No document selection ever mutates a populated reader.
    fn open_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if self.path.is_none() {
                self.previews.clear();
                self.path = Some(path);
            } else if let Err(e) = new_window(Some(&path)) {
                self.notice = Some(format!(
                    "Could not open {} in another window. {e}",
                    path.display()
                ));
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui, t: Palette, canvas: Rect) -> Option<Action> {
        let p = ui.painter().clone();
        let c = canvas.right_bottom() - vec2(156., 30.);
        let bar = Rect::from_center_size(c, vec2(280., 36.));
        p.rect_filled(
            bar.translate(vec2(0., 2.)).expand(1.),
            11,
            Color32::from_black_alpha(16),
        );
        p.rect_filled(bar, 10, t.paper);
        p.rect_stroke(bar, 10, Stroke::new(1., t.edge), StrokeKind::Inside);
        let mut action = None;
        if canvas.width() >= 372.
            && let Some(page) = self.layout.pages.get(self.page as usize)
        {
            let points = self.sizes[self.page as usize][(self.rotation % 2) as usize];
            let zoom = format!("{:.0}%", 100. * page.size.x / points);
            let r = Rect::from_center_size(c - vec2(176., 0.), vec2(62., 34.));
            p.rect_filled(r, 9, t.paper);
            p.rect_stroke(r, 9, Stroke::new(1., t.edge), StrokeKind::Inside);
            if button(ui, r, "Actual size  ·  Ctrl+Shift+1", t.hover) {
                action = Some(Action::Preset(100));
            }
            label(&p, r.center(), &zoom, 12.5, t.fg);
        }
        let pen = Stroke::new(1.45, t.fg);
        for dir in [-1, 1] {
            let d = dir as f32;
            let at = c + vec2(-68. + d * 54., 0.);
            let next = self.spread.adjacent(self.page, self.count, dir);
            let active = next != self.page;
            if button(
                ui,
                Rect::from_center_size(at, vec2(26., 28.)),
                if dir < 0 {
                    "Previous page"
                } else {
                    "Next page"
                },
                t.hover,
            ) && active
            {
                self.page = next;
            }
            p.add(Shape::line(
                vec![
                    at + vec2(-2. * d, -4.5),
                    at + vec2(2.5 * d, 0.),
                    at + vec2(-2. * d, 4.5),
                ],
                Stroke::new(1.6, if active { t.fg } else { t.muted }),
            ));
            let z = c + vec2(44. + d * 24., 0.);
            if button(
                ui,
                Rect::from_center_size(z, vec2(30., 28.)),
                if dir < 0 { "Zoom out" } else { "Zoom in" },
                t.hover,
            ) {
                action = Some(if dir < 0 {
                    Action::ZoomOut
                } else {
                    Action::ZoomIn
                })
            }
            p.line_segment([z - vec2(5., 0.), z + vec2(5., 0.)], pen);
            if dir > 0 {
                p.line_segment([z - vec2(0., 5.), z + vec2(0., 5.)], pen);
            }
        }
        let counter = if self.count > 0 {
            format!("{} / {}", self.page + 1, self.count)
        } else {
            "…".into()
        };
        label(&p, c - vec2(68., 0.), &counter, 12.5, t.fg);
        for x in [3., 85.] {
            p.vline(c.x + x, c.y - 8. ..=c.y + 8., Stroke::new(1., t.edge));
        }
        let f = c + vec2(112., 0.);
        let fit = self.fit != Fit::Page || self.zoom != 1.;
        if button(
            ui,
            Rect::from_center_size(f, vec2(38., 28.)),
            if fit {
                "Fit page  ·  F"
            } else {
                "Fit width  ·  F"
            },
            t.hover,
        ) {
            action = Some(if fit {
                Action::FitPage
            } else {
                Action::FitWidth
            })
        }
        let sz = if fit { vec2(10., 14.) } else { vec2(16., 11.) };
        p.rect_stroke(Rect::from_center_size(f, sz), 1, pen, StrokeKind::Middle);
        if !fit {
            for x in [-4., 4.] {
                p.vline(f.x + x, f.y - 3. ..=f.y + 3., pen);
            }
        }
        action
    }

    fn about(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.visuals_mut().hyperlink_color = Palette::new(ui.visuals().dark_mode).accent;
        ui.set_width((ctx.content_rect().width() - 64.).min(340.));
        ui.spacing_mut().item_spacing.y = 9.;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(48., 48.), Sense::hover());
            mark(ui.painter(), rect.center(), 42.);
            ui.vertical(|ui| {
                ui.heading("Rune RS");
                ui.weak("Beta 1   ·   Windows x64");
            });
        });
        ui.separator();
        ui.label("Read, annotate and organize PDFs locally.");
        ui.label("Save As writes a new copy and leaves the original intact.");
        ui.small("Built with Rust, egui and PDFium. See the included notices for licenses.");
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui
                .link("Support Rune")
                .on_hover_text("Open ko-fi.com/danialjaved in your browser")
                .clicked()
                && !window::open_web("https://ko-fi.com/danialjaved")
            {
                self.notice = Some("Could not open the support page.".into());
            }
            ui.weak("Optional · Ko-fi");
        });
    }
    fn dialogs(&mut self, ctx: &Context) {
        if matches!(self.dialog, Some(Action::Settings | Action::Styles)) {
            self.settings_dialog(ctx);
            return;
        }
        if self.dialog == Some(Action::Properties) {
            self.properties_dialog(ctx);
            return;
        }
        if let Some(kind) = self.dialog {
            let mut shown = true;
            Window::new(if kind == Action::About {
                "About Rune"
            } else {
                "Keyboard shortcuts"
            })
            .open(&mut shown)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                if kind == Action::About {
                    self.about(ctx, ui);
                } else {
                    ScrollArea::vertical()
                        .max_height(ctx.content_rect().height() * 0.72)
                        .show(ui, |ui| {
                            Grid::new("keys").spacing(vec2(32., 7.)).show(ui, |ui| {
                                for (title, key) in [
                                    ("Open PDF", "Ctrl+O / Ctrl+T"),
                                    ("Find a command", "Ctrl+K"),
                                    ("New window", "Ctrl+N"),
                                    ("Reopen closed PDF", "Ctrl+Shift+T"),
                                    ("Settings", "Ctrl+,"),
                                    ("Scroll / pan (optional)", "j k / h l"),
                                    ("First / last (optional)", "gg / Shift+G"),
                                    ("Next / previous (optional)", "n / p"),
                                    ("Close window", "Ctrl+W"),
                                    ("Sidebar", "F9"),
                                    ("Next / previous form field", "F6 / Shift+F6"),
                                    ("Activate field / apply", "Enter / Ctrl+Enter"),
                                    ("Save new PDF copy", "Ctrl+Shift+S"),
                                    ("Export page as PNG", "Ctrl+Shift+E"),
                                    ("Document properties", "Ctrl+D"),
                                    ("Highlight / underline", "Ctrl+H / Ctrl+U"),
                                    ("Pen / note", "Ctrl+E / Ctrl+6"),
                                    ("Undo / redo", "Ctrl+Z / Ctrl+Y"),
                                    ("Find / next match", "Ctrl+F / F3"),
                                    ("Go to page", "Ctrl+G / Ctrl+Shift+N"),
                                    ("Back / forward", "Alt+Left / Alt+Right"),
                                    ("Screen down / up", "Space / Shift+Space"),
                                    ("Jump ten pages", "Shift+PgUp / PgDn"),
                                    ("Select page text", "Ctrl+A"),
                                    ("Strikeout", "Ctrl+Shift+X"),
                                    ("Single / continuous", "Ctrl+1"),
                                    ("Facing / separate cover", "Ctrl+3 / Ctrl+4"),
                                    ("Actual size", "Ctrl+Shift+1"),
                                    ("Night mode", "Ctrl+I"),
                                    ("Full screen / present", "F11 / Ctrl+L"),
                                    ("Select text / copy", "Drag over text / Ctrl+C"),
                                    ("Bookmark", "Ctrl+B"),
                                    ("Rename bookmark", "F2"),
                                    ("Turn page", "Left / Right"),
                                    ("First / last", "Home / End"),
                                    ("Zoom", "Ctrl++ / Ctrl+-"),
                                    ("Fit page / width", "Ctrl+0 / Ctrl+2"),
                                    ("Rotate right / left", "Ctrl+R / Ctrl+Shift+R"),
                                ] {
                                    ui.label(title);
                                    ui.label(key);
                                    ui.end_row();
                                }
                            });
                        });
                }
            });
            if !shown || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.dialog = None
            }
        }
        if let Some(msg) = self.notice.as_ref() {
            let mut shown = true;
            Window::new("Rune").open(&mut shown).show(ctx, |ui| {
                ui.label(msg);
            });
            if !shown {
                self.notice = None
            }
        }
    }
}

impl eframe::App for Shell {
    fn on_exit(&mut self) {
        let _ = self.remember_close();
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = Palette::new(ui.visuals().dark_mode);
        let Palette {
            paper,
            bg,
            fg,
            muted,
            hover,
            ..
        } = t;
        let area = ui.max_rect();
        let p = ui.painter().clone();
        self.receive(&ctx);
        if self.presenting {
            self.slide(ui);
            return;
        }
        let canvas = Rect::from_min_max(pos2(area.left(), HEIGHT + 1.), area.max);
        p.rect_filled(area, 0, bg);
        p.rect_filled(
            Rect::from_min_max(area.min, pos2(area.right(), HEIGHT)),
            0,
            paper,
        );
        p.hline(area.x_range(), HEIGHT, Stroke::new(1., t.edge));
        mark(&p, pos2(18., 17.), 18.);
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let loaded = self.path.is_some() && self.error.is_none();
        self.power.set(
            self.owner.is_some()
                && self.settings.awake
                && self.count > 0
                && ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false)),
        );
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(true)))
        }) {
            self.refresh_recent();
            if self.draft.is_none() {
                self.load_settings(&ctx);
            }
        }
        let mut action = menus::show(
            ui,
            loaded,
            !self.side.hidden,
            self.side.bookmarks.contains_key(&self.page),
            &self.editor,
            self.single_page,
            self.night,
            &self.history,
            self.spread,
            &self.recent,
        );
        if loaded && sidebar::toggle(ui, t) {
            action = Some(Action::Sidebar);
        }
        if self.draft.is_some() {
            action = None;
        }
        if self.rename.is_some() {
            action = None;
            self.bookmark_dialog(&ctx);
        }
        if action == Some(Action::Commands) && !self.editor.blocked() && self.dialog.is_none() {
            self.palette.get_or_insert_with(Default::default);
            self.find.mode = None;
            self.find.target = None;
            action = None;
        }
        if self.palette.is_some() {
            action = self.command_palette(&ctx);
            if ctx.input(|i| i.viewport().close_requested()) {
                self.palette = None;
            }
        }
        let right = area.right();
        if self.owner.is_some() && !self.fullscreen {
            for (i, name) in ["Close", "Maximize or restore", "Minimize"]
                .iter()
                .enumerate()
            {
                let c = pos2(right - BUTTON * (i as f32 + 0.5), 17.);
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if button(
                    ui,
                    Rect::from_center_size(c, vec2(BUTTON, HEIGHT)),
                    name,
                    if i == 0 {
                        Color32::from_rgb(223, 64, 69)
                    } else {
                        hover
                    },
                ) {
                    if i == 0 {
                        action = Some(Action::Close);
                    } else {
                        ctx.send_viewport_cmd(match i {
                            1 => ViewportCommand::Maximized(!max),
                            _ => ViewportCommand::Minimized(true),
                        });
                    }
                }
                let s = Stroke::new(1., fg);
                let line = |x, y| p.line_segment([c - vec2(x, y), c + vec2(x, y)], s);
                match i {
                    0 => {
                        line(5., 5.);
                        line(-5., 5.);
                    }
                    1 => {
                        let r = Rect::from_center_size(c, Vec2::splat(if max { 8. } else { 10. }));
                        if max {
                            p.rect_stroke(r.translate(vec2(1., -1.)), 1, s, StrokeKind::Inside);
                        }
                        p.rect_stroke(
                            if max { r.translate(vec2(-1., 1.)) } else { r },
                            1,
                            s,
                            StrokeKind::Inside,
                        );
                    }
                    _ => {
                        line(5., 0.);
                    }
                }
            }
        }
        let name = self
            .path
            .as_ref()
            .and_then(|f| f.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Rune RS Beta");

        let title_rect = Rect::from_min_max(
            pos2(window::MENU_END + 4., 0.),
            pos2(right - 3. * BUTTON - 8., HEIGHT),
        );
        let center = area.center().x.clamp(
            title_rect.left() + title_rect.width().min(250.) / 2.,
            title_rect.right() - title_rect.width().min(250.) / 2.,
        );
        label(
            &p.with_clip_rect(title_rect),
            pos2(center, 17.),
            &self.editor.title(name),
            13.,
            muted,
        );
        if self.path.is_none() && !self.recent.is_empty() {
            action = self.home(ui, canvas, t).or(action);
        }
        let mut open = action == Some(Action::Open);
        if (self.path.is_none() && self.recent.is_empty()) || self.error.is_some() {
            let c = canvas.center();
            mark(&p, c - vec2(0., 86.), 54.);
            label(&p, c - vec2(0., 28.), "Rune RS Beta", 26., fg);
            label(
                &p,
                c + vec2(0., 5.),
                self.error.unwrap_or("Drop a PDF here to start reading"),
                14.,
                muted,
            );
            let r = Rect::from_center_size(c + vec2(0., 61.), vec2(148., 38.));
            p.rect_filled(r, 8, Color32::from_rgb(24, 103, 202));
            open |= button(ui, r, "Choose a PDF", Color32::from_white_alpha(26));
            label(&p, r.center(), "Open PDF", 14., Color32::WHITE);
            label(&p, c + vec2(0., 102.), "Ctrl + O", 12., muted);
        }

        #[cfg(debug_assertions)]
        if key(Key::F12) {
            ctx.request_screenshot(|img| {
                let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("target")
                    .join(format!("preview-{}.png", std::process::id()));
                if let Ok(out) = std::fs::File::create(path) {
                    let [w, h] = img.resolution();
                    let mut enc = png::Encoder::new(out, w as u32, h as u32);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    if let Ok(mut writer) = enc.write_header() {
                        let _ = writer.write_image_data(img.as_raw());
                    }
                }
            });
        }
        let mut paths = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_owned())
                .collect::<Vec<_>>()
        });
        if open && let Some(path) = window::choose(self.owner) {
            paths.push(path);
        }
        match action {
            Some(Action::Recent(n)) => paths.extend(self.recent.get(n).cloned()),
            Some(Action::Reopen) => {
                if let Some(path) = self.reopen() {
                    paths.push(path)
                } else {
                    self.notice = Some("No recently closed PDF is available.".into());
                }
            }
            _ => {}
        }
        if self.draft.is_none() && !paths.is_empty() {
            self.open_paths(paths);
            ctx.request_repaint();
        }
        self.editor.close(&ctx, action == Some(Action::Close));
        if self.dialog == Some(Action::Properties) {
            action = None;
        }
        if self.editor.blocked() {
            action = None;
        }
        match action {
            Some(Action::Fullscreen) => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            }
            Some(Action::Present)
                if self.count > 0 && !self.editor.busy() && self.dialog.is_none() =>
            {
                self.presenting = true;
                self.find.target = None;
                self.editor.clear_position();
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                ctx.request_repaint();
                return;
            }
            None if self.fullscreen
                && key(Key::Escape)
                && self.dialog.is_none()
                && self.find.mode.is_none()
                && !self.editor.blocked()
                && self.editor.tool == editor::Tool::Read =>
            {
                self.fullscreen = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            Some(Action::New) => {
                if let Err(e) = new_window(None) {
                    self.notice = Some(e.to_string())
                }
            }
            Some(Action::Help | Action::About) => self.dialog = action,
            Some(Action::Settings | Action::Styles) if self.dialog.is_none() => {
                self.style_index = match self.editor.tool {
                    editor::Tool::Draw(document::Kind::Highlight) => 1,
                    editor::Tool::Draw(document::Kind::Underline) => 2,
                    editor::Tool::Draw(document::Kind::Strike) => 3,
                    _ => 0,
                };
                self.draft = Some(self.settings);
                self.dialog = action;
            }
            Some(Action::Properties) if self.count > 0 => self.dialog = action,
            Some(Action::Sidebar) => {
                self.side.hidden = !self.side.hidden;
                self.side.jump = true;
            }
            Some(Action::Bookmark) => {
                self.set_bookmark(
                    self.page,
                    (!self.side.bookmarks.contains_key(&self.page)).then(String::new),
                );
            }
            Some(Action::Rename) => {
                if let Some(name) = self.side.bookmarks.get(&self.page) {
                    self.rename = Some((self.page, name.clone()));
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
        let settings_open = self.draft.is_some();
        self.dialogs(&ctx);
        self.editor
            .dialog(&ctx, self.owner, self.state_root.as_deref());
        self.export_dialog(&ctx);
        if !loaded {
            return;
        }
        if self.count == 0 {
            if self.reader.idle() {
                let file = self.path.clone().unwrap();
                ctx.send_viewport_cmd(ViewportCommand::Title(format!(
                    "{}  —  Rune RS Beta",
                    file.file_name().unwrap_or_default().to_string_lossy()
                )));
                self.reader.request(Job::Open(file));
            }
            label(&p, canvas.center(), "Opening document…", 14., muted);
            return;
        }
        if !settings_open && self.palette.is_none() && self.rename.is_none() {
            self.tool_actions(&ctx, action);
        }
        self.reading(ui, t, canvas, action);
        self.inspector(&ctx);
    }
}
