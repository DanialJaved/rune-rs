use super::*;
use std::{fs, io, path::Path};

pub(super) fn entry(root: &Path, path: &Path) -> PathBuf {
    let doc = state::document_dir(root, path);
    root.join("recent")
        .join(doc.file_name().unwrap())
        .with_extension("recent")
}
fn list(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(items) = fs::read_dir(root.join("recent")) else {
        return files;
    };
    let mut dated = Vec::new();
    for item in items.flatten() {
        let file = item.path();
        if file.extension().is_none_or(|s| s != "recent") {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        if !meta.is_file() || meta.len() > 131072 {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let path = PathBuf::from(text);
        if path.is_absolute() && entry(root, &path) == file {
            dated.push((meta.modified().ok(), path));
        }
    }
    dated.sort_unstable_by(|a, b| b.cmp(a));
    for (_, path) in dated {
        if files.len() < 30 {
            files.push(path);
        } else {
            let _ = fs::remove_file(entry(root, &path));
        }
    }
    files
}

impl Shell {
    pub(super) fn refresh_recent(&mut self) {
        self.previews.clear();
        if let Some(root) = &self.state_root {
            self.recent = list(root);
        }
    }
    pub(super) fn remember_open(&mut self) {
        self.side.hidden = !self.settings.sidebar;
        self.find.select_mode = self.settings.select;
        let (Some(root), Some(path)) = (&self.state_root, &self.path) else {
            return;
        };
        let Ok(absolute) = std::path::absolute(path) else {
            return;
        };
        if let Err(e) = state::write(&entry(root, path), &absolute.to_string_lossy()) {
            self.notice = Some(format!("Could not update recent documents. {e}"));
        } else if let Some(session) = &self.session
            && let Err(e) = session.register(&entry(root, path))
        {
            self.notice = Some(format!("Could not update the reading session. {e}"));
        }
        let position = state::document_dir(root, path).join("view");
        if let Ok(text) = fs::read_to_string(position) {
            let parts = text.split_whitespace().collect::<Vec<_>>();
            if let [page, rotation, fit, zoom, spread, paged, fraction] = parts.as_slice() {
                self.page = page.parse::<i32>().unwrap_or(0).clamp(0, self.count - 1);
                self.rotation = rotation.parse::<i32>().unwrap_or(0).rem_euclid(4);
                self.fit = match *fit {
                    "Width" => Fit::Width,
                    "Fixed" => Fit::Fixed,
                    "Automatic" => Fit::Automatic,
                    _ => Fit::Page,
                };
                self.zoom = zoom
                    .parse::<f32>()
                    .ok()
                    .filter(|x| (0.25..=5.).contains(x))
                    .unwrap_or(1.);
                self.spread = match *spread {
                    "Facing" => Spread::Facing,
                    "Cover" => Spread::Cover,
                    _ => Spread::Single,
                };
                self.single_page = *paged == "true";
                self.resume = fraction
                    .parse::<f64>()
                    .ok()
                    .filter(|v| (0.0..=1.0).contains(v));
                self.side.jump = true;
            }
        }
        self.refresh_recent();
    }
    pub(super) fn remember_close(&self) -> io::Result<()> {
        let (Some(root), Some(path)) = (&self.state_root, &self.path) else {
            return Ok(());
        };
        let file = entry(root, path);
        if self.count == 0 || self.error.is_some() || !file.is_file() {
            return Ok(());
        }
        let mut fraction = 0.;
        if let Some(key) = self.layout.key
            && !self.presenting
        {
            let n = self.page as usize;
            let height = key.0.y;
            let span = self.layout.pages[n].row_size.y - height;
            if span > 0. {
                fraction =
                    ((self.scroll - self.layout.jump(n, height)) / span as f64).clamp(0., 1.);
            }
        }
        let view = format!(
            "{} {} {:?} {} {:?} {} {fraction}",
            (0..=self.page)
                .rev()
                .map(|n| self.editor.source_page(n))
                .find(|&id| id >= 0)
                .unwrap_or(0),
            self.rotation,
            self.fit,
            self.zoom,
            self.spread,
            self.single_page
        );
        state::write(&state::document_dir(root, path).join("view"), &view)?;
        state::write(
            &root.join("last-closed"),
            &file.file_name().unwrap().to_string_lossy(),
        )
    }
    pub(super) fn reopen(&self) -> Option<PathBuf> {
        let root = self.state_root.as_ref()?;
        let id = fs::read_to_string(root.join("last-closed")).ok()?;
        list(root)
            .into_iter()
            .find(|p| entry(root, p).file_name() == Some(std::ffi::OsStr::new(&id)))
    }
    pub(super) fn forget(&mut self, n: usize) {
        if let Some(root) = &self.state_root
            && let Some(path) = self.recent.get(n)
        {
            if let Err(e) = fs::remove_file(entry(root, path))
                && e.kind() != io::ErrorKind::NotFound
            {
                self.notice = Some(format!("Could not remove recent entry. {e}"));
                return;
            }
            self.previews.remove(path);
            self.recent.remove(n);
        }
    }
    pub(super) fn home(&mut self, ui: &mut Ui, area: Rect, t: Palette) -> Option<Action> {
        let rect = Rect::from_center_size(
            area.center(),
            vec2(
                (area.width() - 64.).min(760.),
                (area.height() - 56.).min(640.),
            ),
        );
        let mut body = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        let mut action = None;
        let mut remove = None;
        body.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(44.), Sense::hover());
            mark(ui.painter(), r.center(), 40.);
            ui.label(RichText::new("Rune").size(28.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        Button::new(RichText::new("Open PDF…").color(Color32::WHITE))
                            .fill(Color32::from_rgb(24, 103, 202))
                            .min_size(vec2(120., 36.)),
                    )
                    .clicked()
                {
                    action = Some(Action::Open);
                }
            });
        });
        body.add_space(24.);
        body.horizontal(|ui| {
            ui.label(RichText::new("Recent documents").size(18.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak("Drop a PDF here  ·  Ctrl+O");
            });
        });
        body.add_space(12.);
        ScrollArea::vertical()
            .id_salt("recent")
            .show(&mut body, |ui| {
                let grid = self.settings.previews;
                let cols = if grid {
                    (ui.available_width() / 180.).floor().max(1.) as usize
                } else {
                    1
                };
                let gap = 12.;
                let width = (ui.available_width() + gap) / cols as f32 - gap;
                let height = if grid { 204. } else { 62. };
                let mut row = Rect::NOTHING;
                for (n, path) in self.recent.iter().enumerate() {
                    if n % cols == 0 {
                        row = ui
                            .allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
                            .0;
                        if grid {
                            ui.add_space(9.);
                        }
                    }
                    let r = Rect::from_min_size(
                        row.min + vec2((n % cols) as f32 * (width + gap), 0.),
                        vec2(width, height),
                    );
                    let mut hit = r;
                    if !grid {
                        hit.max.x -= 48.;
                    }
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let parent = path.parent().unwrap_or(Path::new(""));
                    let folder = if grid {
                        parent.file_name().unwrap_or(parent.as_os_str())
                    } else {
                        parent.as_os_str()
                    }
                    .to_string_lossy();
                    let response = ui.interact(hit, ui.scope_id().with(path), Sense::click());
                    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.as_ref()));
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        7,
                        if response.hovered() || response.has_focus() {
                            t.hover
                        } else {
                            t.paper
                        },
                    );
                    if grid {
                        let center = r.center_top() + vec2(0., 76.);
                        match self.previews.get(path) {
                            Some(Some(tex)) => {
                                let size = tex.resolution_vec2();
                                let preview = Rect::from_center_size(
                                    center,
                                    size * ((width - 48.) / size.x).min(124. / size.y),
                                );
                                p.rect_filled(
                                    preview.translate(vec2(1., 2.)).expand(1.),
                                    1,
                                    Color32::from_black_alpha(35),
                                );
                                p.image(
                                    tex.id(),
                                    preview,
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            }
                            image => {
                                if image.is_none()
                                    && self.reader.idle()
                                    && ui.is_rect_visible(r)
                                    && self.error.is_none()
                                {
                                    self.reader.request(Job::Preview(path.clone()));
                                }
                                let sheet = Rect::from_center_size(center, vec2(70., 92.));
                                p.rect_filled(sheet, 5, t.bg);
                                p.rect_stroke(
                                    sheet,
                                    5,
                                    Stroke::new(1., t.edge),
                                    StrokeKind::Inside,
                                );
                                label(p, center, "PDF", 17., t.muted);
                            }
                        }
                    }
                    let clip = p.with_clip_rect(hit.shrink(8.));
                    for (value, y, size, color) in [
                        (name.as_ref(), 21., 15., t.fg),
                        (folder.as_ref(), 42., 12., t.muted),
                    ] {
                        let mut job = text::LayoutJob::simple_singleline(
                            value.into(),
                            FontId::proportional(size),
                            color,
                        );
                        job.wrap = text::TextWrapping::truncate_at_width(hit.width() - 24.);
                        let galley = clip.layout_job(job);
                        clip.galley(
                            r.left_bottom() + vec2(12., y - 62. - galley.size().y / 2.),
                            galley,
                            color,
                        );
                    }
                    if response.on_hover_text(path.display().to_string()).clicked() {
                        action = Some(Action::Recent(n));
                    }
                    let at = if grid {
                        r.right_top() + vec2(-16., 16.)
                    } else {
                        r.right_center() - vec2(23., 0.)
                    };
                    if button(
                        ui,
                        Rect::from_center_size(at, Vec2::splat(30.)),
                        &format!("Remove {} from recent documents", path.display()),
                        t.hover,
                    ) {
                        remove = Some(n);
                    }
                    label(ui.painter(), at, "×", 18., t.muted);
                }
            });
        if let Some(n) = remove {
            self.forget(n);
        }
        action
    }
}
