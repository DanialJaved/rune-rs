#![windows_subsystem = "windows"]
mod document;
mod menus;
mod sidebar;
use menus::Action;
use sidebar::Sidebar;
use std::process::Command;
mod window;
use document::{Reader, Request};
use eframe::egui::*;
use std::path::PathBuf;
use window::{BUTTON, HEIGHT};

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1024., 760.])
            .with_min_inner_size([520., 360.])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Rune",
        opts,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
            let owner = window::attach(cc);
            let mut shell = Shell {
                owner,
                reader: Reader::start(move || ctx.request_repaint()),
                path: None,
                page: 0,
                count: 0,
                texture: None,
                last: None,
                rendered: None,
                error: None,
                wide: false,
                scroll: 0.,
                side: Sidebar::default(),
                rotation: 0,
                zoom: 1.,
                pan: 0.,
                dialog: None,
                notice: None,
            };
            shell.open_paths(std::env::args_os().skip(1).map(PathBuf::from));
            Ok(Box::new(shell))
        }),
    )
}
struct Shell {
    owner: Option<windows_sys::Win32::Foundation::HWND>,
    reader: Reader,
    path: Option<PathBuf>,
    page: i32,
    count: i32,
    texture: Option<TextureHandle>,
    last: Option<Request>,
    rendered: Option<Request>,
    error: Option<&'static str>,
    wide: bool,
    scroll: f32,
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
    }
    command.spawn()?;
    Ok(())
}

impl Shell {
    // One PDF per process. No document selection ever mutates a populated reader.
    fn open_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if self.path.is_none() {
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
        let pen = Stroke::new(1.45, t.fg);
        for dir in [-1, 1] {
            let d = dir as f32;
            let at = c + vec2(-68. + d * 54., 0.);
            let active = (0..self.count).contains(&(self.page + dir));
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
                self.page += dir;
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
        let fit = self.wide || self.zoom != 1.;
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

    fn dialogs(&mut self, ctx: &Context) {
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
                    ui.label("Rune  ·  Single-document prototype");
                    ui.label("Rust, egui and PDFium");
                } else {
                    Grid::new("keys").spacing(vec2(32., 7.)).show(ui, |ui| {
                        for (title, key) in [
                            ("Open PDF", "Ctrl+O / Ctrl+T"),
                            ("New window", "Ctrl+N"),
                            ("Close window", "Ctrl+W"),
                            ("Sidebar", "F9"),
                            ("Bookmark", "Ctrl+B"),
                            ("Turn page", "← / →"),
                            ("First / last", "Home / End"),
                            ("Zoom", "Ctrl++ / Ctrl+−"),
                            ("Fit page / width", "Ctrl+0 / Ctrl+2"),
                            ("Rotate right / left", "Ctrl+R / Ctrl+Shift+R"),
                        ] {
                            ui.label(title);
                            ui.label(key);
                            ui.end_row();
                        }
                    });
                }
            });
            if !shown || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.dialog = None
            }
        }
        if let Some(msg) = self.notice.as_ref() {
            let mut shown = true;
            Window::new("Window unavailable")
                .open(&mut shown)
                .show(ctx, |ui| {
                    ui.label(msg);
                });
            if !shown {
                self.notice = None
            }
        }
    }
}

impl eframe::App for Shell {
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
        let mut canvas = Rect::from_min_max(pos2(area.left(), HEIGHT + 1.), area.max);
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
        let mut action = menus::show(
            ui,
            loaded,
            !self.side.hidden,
            self.side.bookmarks.contains(&self.page),
        );
        if loaded && sidebar::toggle(ui, t) {
            action = Some(Action::Sidebar);
        }
        let right = area.right();
        if self.owner.is_some() {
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
                    ctx.send_viewport_cmd(match i {
                        0 => ViewportCommand::Close,
                        1 => ViewportCommand::Maximized(!max),
                        _ => ViewportCommand::Minimized(true),
                    });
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
            .unwrap_or("Rune");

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
            name,
            13.,
            muted,
        );
        let mut open = action == Some(Action::Open);
        if self.path.is_none() || self.error.is_some() {
            let c = canvas.center();
            mark(&p, c - vec2(0., 86.), 54.);
            label(&p, c - vec2(0., 28.), "Rune", 26., fg);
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

        if cfg!(debug_assertions) && key(Key::F12) {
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
        if !paths.is_empty() {
            self.open_paths(paths);
            ctx.request_repaint();
        }
        match action {
            Some(Action::Close) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Some(Action::New) => {
                if let Err(e) = new_window(None) {
                    self.notice = Some(e.to_string())
                }
            }
            Some(Action::Help | Action::About) => self.dialog = action,
            Some(Action::Sidebar) => {
                self.side.hidden = !self.side.hidden;
                self.side.jump = true;
            }
            Some(Action::Bookmark) => {
                if !self.side.bookmarks.insert(self.page) {
                    self.side.bookmarks.remove(&self.page);
                }
            }
            _ => {}
        }
        self.dialogs(&ctx);
        if !loaded {
            return;
        }
        let path = self.path.clone().unwrap();
        let dpi = ctx.pixels_per_point();
        let old = self.page;
        let mut need = None;
        let mut picked = false;
        if !self.side.hidden {
            let width = (canvas.width() * 0.21).clamp(164., 212.);
            let panel = Rect::from_min_size(canvas.min, vec2(width, canvas.height()));
            let (select, missing) = self.side.draw(ui, panel, t, self.page, self.count);
            need = missing;
            if let Some(n) = select {
                self.page = n;
                picked = true;
            }
            canvas.min.x = panel.right() + 1.;
        }
        let mut view = canvas.shrink(16.);
        view.max.y -= 44.;
        action = self.controls(ui, t, canvas).or(action);
        let reading = !Popup::is_any_open(&ctx) && self.dialog.is_none() && self.notice.is_none();
        let over =
            reading && ctx.input(|i| i.pointer.hover_pos().is_some_and(|pt| view.contains(pt)));
        let wheel = if over {
            ctx.input(|i| i.smooth_scroll_delta())
        } else {
            Vec2::ZERO
        };
        if reading && key(Key::F) {
            action = Some(if self.wide || self.zoom != 1. {
                Action::FitPage
            } else {
                Action::FitWidth
            })
        }
        let before = (self.wide, self.zoom, self.rotation);
        match action {
            Some(Action::FitPage | Action::FitWidth) => {
                self.wide = action == Some(Action::FitWidth);
                self.zoom = 1.;
            }
            Some(Action::Right) => self.rotation = (self.rotation + 1) % 4,
            Some(Action::Left) => self.rotation = (self.rotation + 3) % 4,
            Some(Action::ZoomIn) => self.zoom = (self.zoom * 1.25).min(5.),
            Some(Action::ZoomOut) => self.zoom = (self.zoom / 1.25).max(0.25),
            _ => {}
        }
        if reading {
            if key(Key::ArrowLeft) || key(Key::PageUp) {
                self.page -= 1;
            }
            if key(Key::ArrowRight) || key(Key::PageDown) {
                self.page += 1;
            }
            if key(Key::Home) {
                self.page = 0;
            }
            if key(Key::End) {
                self.page = self.count - 1;
            }
            if over
                && !self.wide
                && self.zoom <= 1.
                && ctx.input(|i| {
                    i.raw
                        .events
                        .iter()
                        .any(|e| matches!(e, Event::MouseWheel { .. }))
                })
            {
                if wheel.y < 0. {
                    self.page += 1;
                } else if wheel.y > 0. {
                    self.page -= 1;
                }
            }
        }
        self.page = self.page.clamp(0, (self.count - 1).max(0));
        if before.2 != self.rotation {
            self.side.thumbs.clear();
        }
        if old != self.page || before != (self.wide, self.zoom, self.rotation) {
            self.pan = 0.;
            self.scroll = 0.;
            self.texture = None;
            if self.page != old && !picked {
                self.side.jump = true;
            }
            ctx.request_repaint();
        }
        let req = Request {
            path,
            page: self.page,
            rotation: self.rotation,
            thumbnail: false,
            bounds: [
                (view.width() * dpi * self.zoom).round() as u32,
                if self.wide {
                    4096
                } else {
                    (view.height() * dpi * self.zoom).round() as u32
                },
            ],
        };
        if self.last.as_ref() != Some(&req) {
            if self.last.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Title(format!(
                    "{}  —  Rune",
                    req.path.file_name().unwrap_or_default().to_string_lossy()
                )));
            }
            self.side.loading = None;
            self.reader.request(req.clone());
            self.last = Some(req.clone());
        }
        if let Some((sent, result)) = self.reader.poll() {
            if sent.thumbnail && sent.rotation == self.rotation {
                if self.side.loading == Some(sent.page) {
                    self.side.loading = None;
                }
                self.side.thumbs.insert(
                    sent.page,
                    result.ok().map(|r| {
                        ctx.load_texture(
                            "thumbnail",
                            ColorImage::from_rgba_unmultiplied(r.size, &r.rgba),
                            TextureOptions::LINEAR,
                        )
                    }),
                );
            } else if sent == req {
                match result {
                    Ok(r) => {
                        self.rendered = Some(req.clone());
                        self.count = r.count;
                        self.texture = Some(ctx.load_texture(
                            "page",
                            ColorImage::from_rgba_unmultiplied(r.size, &r.rgba),
                            TextureOptions::NEAREST,
                        ));
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            ctx.request_repaint();
        }
        if let Some(tex) = &self.texture {
            if let Some(n) = need
                && !self.side.thumbs.contains_key(&n)
                && self.side.loading.is_none()
                && self.rendered.as_ref() == Some(&req)
            {
                self.side.loading = Some(n);
                self.reader.request(Request {
                    page: n,
                    thumbnail: true,
                    bounds: [244, 218],
                    ..req
                });
            }
            let size = tex.resolution_vec2() / dpi;
            let drag = ui
                .interact(view, ui.scope_id().with("hand"), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab)
                .drag_delta();
            let delta = (size - view.size()).max(Vec2::ZERO);
            self.scroll = (self.scroll - wheel.y - drag.y).clamp(0., delta.y);
            self.pan = (self.pan - wheel.x - drag.x).clamp(-delta.x / 2., delta.x / 2.);
            let origin = pos2(
                view.center().x - size.x / 2. - self.pan,
                view.top() + ((view.height() - size.y) / 2.).max(0.) - self.scroll,
            );
            let rect = Rect::from_min_size((origin * dpi).round() / dpi, size);
            let painter = p.with_clip_rect(view.expand(1.));
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            label(&p, view.center(), "Opening page…", 14., muted);
        }
    }
}
