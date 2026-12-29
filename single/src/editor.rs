use super::*;
use document::{Change, Edit, Kind, Mark};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Tool {
    #[default]
    Read,
    Inspect,
    Erase,
    Draw(Kind),
}
impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Inspect => "Select annotation",
            Self::Erase => "Eraser",
            Self::Draw(k) => k.label(),
        }
    }
    fn markup(self) -> Option<Kind> {
        match self {
            Self::Draw(k @ (Kind::Highlight | Kind::Underline | Kind::Strike)) => Some(k),
            _ => None,
        }
    }
}
#[derive(Default, Clone)]
struct History {
    edits: Vec<Edit>,
    redo: Vec<Edit>,
}
struct StampDrag {
    start: Pos2,
    resize: bool,
    preview: Rect,
}
struct FieldDraft {
    style: Option<(u8, [u8; 3])>,
    page: i32,
    field: document::Field,
    text: String,
    choice: Option<usize>,
    focus: bool,
}
struct Draft {
    style: Option<document::BoxStyle>,
    page: i32,
    original: Option<(i32, String)>,
    position: [f32; 2],
    rotation: i32,
    text: String,
    focus: bool,
}
#[derive(Default)]
pub struct Editor {
    pub tool: Tool,
    history: History,
    source_order: Vec<i32>,
    original_sizes: Vec<[f32; 2]>,
    next_insert: i32,
    hidden_marks: std::collections::BTreeMap<i32, String>,
    saved: Vec<Edit>,
    pending: Option<History>,
    save: Option<(PathBuf, Option<Vec<i32>>)>,
    export: Option<document::Export>,
    export_size: Option<u32>,
    running: bool,
    signature: Option<signature::Pad>,
    picture: Option<document::Picture>,
    drag: Option<StampDrag>,
    selected: Option<(i32, Mark)>,
    stroke: Option<(i32, Vec<[f32; 2]>)>,
    draft: Option<Draft>,
    field: Option<FieldDraft>,
    pub scan: Option<document::FieldScan>,
    pub destination: Option<(i32, document::Field)>,
    pub field_focus: Option<(i32, i32)>,
    field_area: Option<Rect>,
    confirm: bool,
    discard: bool,
    message: Option<String>,
    pub web: Option<String>,
}
impl Editor {
    pub(super) fn arm_picture(&mut self, path: &std::path::Path) {
        match document::Picture::open(path) {
            Ok(pic) => {
                self.clear_position();
                self.tool = Tool::Draw(Kind::Picture);
                self.picture = Some(pic);
            }
            Err(e) => self.message = Some(e.into()),
        }
    }
    pub fn activate_field(&mut self, page: i32, a: &document::Field) {
        if a.locked || self.busy() || self.blocked() {
            return;
        }
        self.clear_position();
        self.field_focus = Some((page, a.index));
        if matches!(a.kind, 2 | 3) {
            if a.kind == 2 || !a.checked {
                self.add(
                    page,
                    0,
                    Change::Fill(a.index, a.name.clone(), document::Fill::Check(!a.checked)),
                );
            }
        } else {
            self.field_area = None;
            self.field = Some(FieldDraft {
                page,
                field: a.clone(),
                style: a.style(),
                text: a.value.replace("\r\n", "\n").replace('\r', "\n"),
                choice: a.choice,
                focus: true,
            });
        }
    }
    pub fn locate_field(&mut self, page: i32, rect: Rect, view: Rect, rotation: i32) {
        let Some(d) = &self.field else { return };
        if d.page != page || d.field.kind != 6 || rotation != 0 {
            return;
        }
        let [a, b, c, e] = d.field.bounds;
        let area = Rect::from_min_max(
            rect.min + vec2(a, b) * rect.size(),
            rect.min + vec2(c, e) * rect.size(),
        );
        if view.contains_rect(area)
            && area.width() >= 96.
            && area.height() >= if d.field.multiline { 60. } else { 15. }
        {
            self.field_area = Some(area);
        }
    }
    pub fn clear_position(&mut self) {
        self.selected = None;
        self.drag = None;
        self.stroke = None;
    }
    pub fn source_page(&self, n: i32) -> i32 {
        self.source_order.get(n as usize).copied().unwrap_or(n)
    }
    pub fn can_undo(&self) -> bool {
        !self.busy() && !self.history.edits.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.busy() && !self.history.redo.is_empty()
    }
    pub fn deletable(&self) -> bool {
        !self.busy() && self.selected.as_ref().is_some_and(|(_, m)| !m.locked)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.save.is_some() || self.export.is_some()
    }
    pub fn dirty(&self) -> bool {
        self.history.edits != self.saved
            || self.pending.is_some()
            || self.draft.is_some()
            || self.field.is_some()
    }
    pub fn blocked(&self) -> bool {
        self.draft.is_some()
            || self.field.is_some()
            || self.signature.is_some()
            || self.confirm
            || self.message.is_some()
            || self.export_size.is_some()
            || self.web.is_some()
    }
    pub fn queue_save(&mut self, path: PathBuf) {
        if !self.busy() {
            self.save = Some((path, None))
        }
    }
    pub fn schedule(&mut self, reader: &mut Reader) {
        if self.running || !reader.idle() {
            return;
        }
        if let Some(h) = &self.pending {
            reader.request(Job::Revise(h.edits.clone()));
            self.running = true;
        } else if let Some((path, pages)) = &self.save {
            reader.request(Job::Save(path.clone(), pages.clone()));
            self.running = true;
        } else if let Some(export) = &self.export {
            reader.request(Job::Export(export.clone()));
            self.running = true;
        }
    }
    pub fn exported(&mut self, export: document::Export, result: Result<[usize; 2], &'static str>) {
        self.running = false;
        self.export = None;
        self.message = Some(match result {
            Ok([w, h]) => format!(
                "Exported page {} ({w} × {h} px) to {}",
                export.page + 1,
                export.path.display()
            ),
            Err(e) => e.into(),
        });
    }
    pub fn submitted_style(&self) -> Option<document::BoxStyle> {
        self.draft.as_ref()?.style
    }
    pub fn revised(&mut self, result: Result<(), &'static str>) {
        self.running = false;
        if let Some(h) = self.pending.take() {
            match result {
                Ok(()) => {
                    self.history = h;
                    self.clear_position();
                    self.draft = None;
                    self.field_area = None;
                    self.field = None;
                }
                Err(s) => self.message = Some(s.into()),
            }
        }
    }
    pub fn saved(&mut self, path: PathBuf, result: Result<(), &'static str>) {
        self.running = false;
        let extracted = self.save.take().and_then(|(_, pages)| pages);
        self.message = Some(match result {
            Ok(()) if extracted.is_some() => format!(
                "Verified extracted PDF saved to {}\nThe open document is unchanged.",
                path.display()
            ),
            Ok(()) => {
                self.saved = self.history.edits.clone();
                format!(
                    "Verified PDF copy saved to {}\nThe original remains open.",
                    path.display()
                )
            }
            Err(s) => s.into(),
        });
    }
    fn add(&mut self, page: i32, rotation: i32, change: Change) {
        if self.busy() {
            return;
        }
        let mut h = self.history.clone();
        h.edits.push(Edit {
            page,
            rotation,
            change,
        });
        h.redo.clear();
        self.pending = Some(h);
    }
    fn delete(&mut self, rotation: i32) {
        if self.deletable()
            && let Some((page, m)) = &self.selected
        {
            self.add(*page, rotation, Change::Delete(m.index, m.kind));
        }
    }
    pub fn title(&self, name: &str) -> String {
        let prefix = if self.export.is_some() {
            "Exporting…  ·  "
        } else if self.save.is_some() {
            "Saving…  ·  "
        } else if self.dirty() {
            "* "
        } else {
            ""
        };
        if self.tool == Tool::Read {
            format!("{prefix}{name}")
        } else {
            format!("{prefix}{}  ·  {name}", self.tool.label())
        }
    }
    pub fn close(&mut self, ctx: &Context, requested: bool) {
        let native = ctx.input(|i| i.viewport().close_requested());
        if !requested && !native {
            return;
        }
        if !self.discard && (self.dirty() || self.busy()) {
            if native {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            if !self.busy() {
                self.confirm = true;
            }
        } else if requested {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    pub fn dialog(
        &mut self,
        ctx: &Context,
        owner: Option<windows_sys::Win32::Foundation::HWND>,
        root: Option<&std::path::Path>,
    ) {
        if self.confirm {
            Modal::new(Id::unique("discard")).show(ctx, |ui| {
                ui.heading("Discard unsaved changes?");
                ui.label("Keep reading to save a separate copy with Ctrl+Shift+S.");
                ui.horizontal(|ui| {
                    if ui.button("Keep reading").clicked()
                        || ctx.input(|i| i.key_pressed(Key::Escape))
                    {
                        self.confirm = false
                    }
                    if ui.button("Discard and close").clicked() {
                        self.discard = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
        } else if let Some(url) = self.web.as_ref() {
            let mut open = false;
            let mut cancel = false;
            Modal::new(Id::unique("web link")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 60.).min(440.));
                ui.heading("Open in your browser?");
                ui.label("This address comes from the PDF.");
                ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.4)
                    .show(ui, |ui| {
                        ui.add(Label::new(url.as_str()).wrap().selectable(true));
                    });
                ui.horizontal(|ui| {
                    cancel =
                        ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                    open = ui.button("Open website").clicked();
                });
            });
            if open || cancel {
                if open && !cancel && !window::open_web(url) {
                    self.message = Some("Windows could not open this address.".into());
                }
                self.web = None;
            }
        } else if let Some(message) = self.message.clone() {
            Modal::new(Id::unique("save status")).show(ctx, |ui| {
                ui.set_max_width(360.);
                ui.label(message);
                if ui.button("OK").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                    self.message = None;
                }
            });
        } else if let Some(d) = &mut self.field {
            let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
            let mut apply = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
            let screen = ctx.content_rect();
            let inline = self.field_area.take().filter(|area| {
                let w = area
                    .width()
                    .max(if d.style.is_some() { 320. } else { 210. });
                area.left() + w + 12. <= screen.right() && area.bottom() + 110. <= screen.bottom()
            });
            let id = Id::unique("form value");
            let modal = if let Some(area) = inline {
                Modal::new(id).backdrop_color(Color32::TRANSPARENT).area(
                    Area::new(id)
                        .order(Order::Foreground)
                        .sense(Sense::hover())
                        .fixed_pos(area.min - vec2(6., 6.))
                        .default_size(vec2(area.width(), 110.)),
                )
            } else {
                Modal::new(id)
            };
            modal.show(ctx, |ui| {
                if let Some(area) = inline {
                    ui.set_width(
                        area.width()
                            .max(if d.style.is_some() { 320. } else { 210. }),
                    );
                } else {
                    ui.set_width((screen.width() - 60.).clamp(160., 380.));
                    ui.heading("Fill form");
                    ui.label(&d.field.name);
                }
                let changed = if d.field.kind == 6 {
                    let edit = if d.field.multiline {
                        TextEdit::multiline(&mut d.text).desired_rows(4)
                    } else {
                        TextEdit::singleline(&mut d.text)
                    };
                    let edit = edit
                        .id(id.with((d.page, d.field.index)))
                        .desired_width(f32::INFINITY)
                        .char_limit(8000);
                    let response = if d.field.multiline {
                        let height = inline.map_or_else(
                            || (screen.height() - 230.).clamp(60., 250.),
                            |a| a.height(),
                        );
                        let width = inline.map_or(ui.available_width(), |a| a.width());
                        ui.scope(|ui| {
                            ui.set_width(width);
                            ScrollArea::vertical()
                                .id_salt(("field lines", d.page, d.field.index))
                                .max_height(height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        edit.desired_rows(2)
                                            .min_size(vec2(0., height))
                                            .font(FontId::proportional(16.)),
                                    )
                                })
                                .inner
                        })
                        .inner
                    } else if let Some(area) = inline {
                        ui.add_sized(
                            area.size(),
                            edit.align(Align2::LEFT_CENTER)
                                .font(FontId::proportional((area.height() * 0.55).clamp(13., 28.))),
                        )
                    } else {
                        ui.add(edit)
                    };
                    if !d.field.multiline
                        && response.lost_focus()
                        && ctx.input(|i| i.key_pressed(Key::Enter))
                    {
                        apply = true;
                    }
                    if d.focus {
                        response.request_focus();
                        d.focus = false;
                    }
                    if let Some((size, rgb)) = &mut d.style {
                        ui.horizontal(|ui| {
                            ui.label("Size");
                            let mut auto = *size == 0;
                            if ui.checkbox(&mut auto, "Auto").changed() {
                                *size = if auto { 0 } else { 12 };
                            }
                            if !auto {
                                ui.add(DragValue::new(size).range(6..=72).suffix(" pt"));
                            }
                            ui.separator();
                            ui.label("Colour");
                            ui.color_edit_button_srgb(rgb);
                            if ui.button("Reset").clicked() {
                                (*size, *rgb) = d.field.style().unwrap();
                            }
                        });
                    }
                    d.style != d.field.style()
                        || d.text != d.field.value.replace("\r\n", "\n").replace('\r', "\n")
                } else {
                    let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
                    let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
                    let last = d.field.options.len() - 1;
                    if down {
                        d.choice = Some(d.choice.map_or(0, |i| (i + 1).min(last)));
                    } else if up {
                        d.choice = Some(d.choice.map_or(last, |i| i.saturating_sub(1)));
                    }
                    ui.weak("↑ ↓  Choose an option");
                    ScrollArea::vertical()
                        .id_salt((d.page, d.field.index))
                        .max_height(240.)
                        .show(ui, |ui| {
                            for (i, s) in d.field.options.iter().enumerate() {
                                let row = ui.selectable_value(&mut d.choice, Some(i), s);
                                if (down || up || d.focus) && d.choice == Some(i) {
                                    row.scroll_to_me(None);
                                }
                            }
                        });
                    d.focus = false;
                    d.choice != d.field.choice
                };
                ui.separator();
                ui.horizontal(|ui| {
                    apply |= ui
                        .add_enabled(changed, Button::new("Apply  ·  Ctrl+Enter"))
                        .clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
                apply &= changed;
            });
            if !self.busy() {
                if cancel {
                    self.field_area = None;
                    self.field = None
                } else if apply {
                    let d = self.field.as_ref().unwrap();
                    let value = if d.field.kind == 6 {
                        if let Some((size, rgb)) = d.style
                            && d.style != d.field.style()
                        {
                            document::Fill::Styled(d.text.clone(), size, rgb)
                        } else {
                            document::Fill::Text(d.text.clone())
                        }
                    } else {
                        document::Fill::Choice(d.choice.unwrap())
                    };
                    self.add(
                        d.page,
                        0,
                        Change::Fill(d.field.index, d.field.name.clone(), value),
                    );
                }
            }
        } else if let Some(pad) = &mut self.signature {
            match pad.show(ctx, owner, root) {
                signature::Outcome::Cancel => self.signature = None,
                signature::Outcome::Place(pic) => {
                    self.signature = None;
                    self.picture = Some(pic);
                    self.tool = Tool::Draw(Kind::Picture);
                    self.clear_position();
                }
                signature::Outcome::Wait => {}
            }
        } else if let Some(draft) = &mut self.draft {
            let submit = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
            let (mut ok, mut cancel) = (false, false);
            Modal::new(Id::unique("note")).show(ctx, |ui| {
                let editing = draft.original.is_some();
                let is_box = draft.style.is_some();
                ui.heading(match (is_box, editing) {
                    (true, true) => "Edit text box",
                    (true, false) => "Add text box",
                    (false, true) => "Edit note",
                    _ => "Add note",
                });
                if let Some(s) = &mut draft.style {
                    ui.horizontal(|ui| {
                        for (i, name) in ["Helvetica", "Times", "Courier"].into_iter().enumerate() {
                            ui.selectable_value(&mut s.family, i as u8, name);
                        }
                        ui.add(DragValue::new(&mut s.size).range(6..=96).suffix(" pt"));
                        ui.color_edit_button_srgb(&mut s.rgb);
                    });
                    ui.horizontal(|ui| {
                        ui.toggle_value(&mut s.bold, RichText::new("B").strong());
                        ui.toggle_value(&mut s.italic, RichText::new("I").italics());
                        ui.separator();
                        for (i, name) in ["Left", "Centre", "Right"].into_iter().enumerate() {
                            ui.selectable_value(&mut s.align, i as u8, name);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Wrap width");
                        ui.add(DragValue::new(&mut s.width).range(0..=65535).suffix(" pt"));
                        ui.weak("0 for automatic");
                    });
                }

                let field = ui.add(
                    TextEdit::multiline(&mut draft.text)
                        .desired_rows(4)
                        .desired_width(315.)
                        .char_limit(8000),
                );
                ui.weak("Ctrl+Enter to apply");
                if draft.focus {
                    field.request_focus();
                    draft.focus = false;
                }
                let supported = !is_box || document::BoxStyle::accepts(&draft.text);
                if !supported {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Use printable ASCII and line breaks only.",
                    );
                }
                let valid = supported
                    && !draft.text.trim().is_empty()
                    && (is_box
                        || draft
                            .original
                            .as_ref()
                            .is_none_or(|(_, s)| s.trim() != draft.text.trim()));

                ui.horizontal(|ui| {
                    ok = ui
                        .add_enabled(
                            valid,
                            Button::new(if editing {
                                "Apply changes"
                            } else if is_box {
                                "Add text box"
                            } else {
                                "Add note"
                            }),
                        )
                        .clicked();
                    cancel = ui.button("Cancel").clicked()
                        || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                });
                ok |= submit && valid;
            });
            if ok && !cancel {
                let edit = (
                    draft.page,
                    draft.rotation,
                    if let Some(style) = draft.style {
                        Change::Text(
                            draft.original.as_ref().map(|o| o.0),
                            draft.position,
                            draft.text.trim().to_owned(),
                            style,
                        )
                    } else {
                        match &draft.original {
                            Some((index, _)) => {
                                Change::EditNote(*index, draft.text.trim().to_owned())
                            }
                            None => Change::Note(draft.position, draft.text.trim().to_owned()),
                        }
                    },
                );
                self.add(edit.0, edit.1, edit.2);
            } else if cancel {
                self.draft = None;
            }
        }
    }
}

fn local(r: Rect, pt: Pos2) -> [f32; 2] {
    let v = ((pt - r.min) / r.size()).clamp(Vec2::ZERO, Vec2::splat(1.));
    [v.x, v.y]
}
fn project(r: Rect, [x, y]: [f32; 2]) -> Pos2 {
    r.min + r.size() * vec2(x, y)
}
fn box_rect(r: Rect, m: &Mark) -> Rect {
    let [l, t, u, b] = m.bounds;
    Rect::from_min_max(project(r, [l, t]), project(r, [u, b]))
}
pub(super) fn hit(marks: &[Mark], r: Rect, pt: Pos2) -> Option<&Mark> {
    marks
        .iter()
        .rev()
        .find(|m| box_rect(r, m).expand(4.).contains(pt))
}
pub(super) fn erase_preview(p: &Painter, marks: &[Mark], r: Rect, pt: Pos2) {
    if let Some(m) = hit(marks, r, pt) {
        let color = if m.locked {
            Color32::GRAY
        } else {
            Color32::from_rgb(225, 54, 55)
        };
        p.rect_stroke(
            box_rect(r, m).expand(3.),
            2,
            Stroke::new(2., color),
            StrokeKind::Middle,
        );
    }
}
// Join neighboring glyphs along the line axis, keeping line breaks separate.
fn lines(letters: &[Letter], rot: i32) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = vec![];
    let axis = (rot % 2) as usize;
    let cross = 1 - axis;
    let mut separate = false;
    for c in letters {
        if c.value == '\r' || c.value == '\n' {
            separate = true;
            continue;
        }
        let v = c.bounds;
        if v[2] <= v[0] || v[3] <= v[1] || c.value.is_whitespace() {
            continue;
        }
        if !separate
            && let Some(prev) = out.last_mut()
            && prev[cross + 2].min(v[cross + 2]) > prev[cross].max(v[cross])
            && prev[axis].max(v[axis]) - prev[axis + 2].min(v[axis + 2]) < 0.035
        {
            for j in 0..2 {
                prev[j] = prev[j].min(v[j]);
                prev[j + 2] = prev[j + 2].max(v[j + 2]);
            }
        } else {
            out.push(v)
        }
        separate = false;
    }
    out
}

impl Shell {
    fn markup(&mut self, kind: Kind) {
        if let Some((n, a, b)) = self.find.selection.take()
            && let Some(Some(sheet)) = self.pages.get(&n)
        {
            let Some(chars) = sheet.letters.get(a.min(b)..=a.max(b)) else {
                return;
            };
            let quads = lines(chars, self.rotation);
            if !quads.is_empty() {
                self.editor.add(
                    n,
                    self.rotation,
                    Change::Markup(kind, quads, self.settings.paint(kind)),
                );
            }
        }
    }
    pub(super) fn insert_blank(&mut self, n: i32) {
        if self.editor.busy() || self.editor.blocked() || self.rename.is_some() {
            return;
        }
        if let Some(&size) = self.sizes.get(n as usize) {
            self.editor.next_insert -= 1;
            self.editor
                .add(n + 1, 0, Change::Blank(self.editor.next_insert, size));
        }
    }
    pub(super) fn drop_pages(&mut self, n: i32, at: i32) {
        if self.editor.busy() || self.editor.blocked() || self.rename.is_some() {
            return;
        }
        let pages = if self.side.selected.contains(&n) {
            self.extraction_pages()
        } else {
            vec![n]
        };
        let dest = at - pages.partition_point(|&i| i < at) as i32;
        if pages.iter().enumerate().any(|(i, &p)| p != dest + i as i32) {
            self.editor.add(dest, 0, Change::MovePages(pages));
        }
    }

    // Reconstruct stable page identities from the accepted history, including undo.
    pub(super) fn remap_pages(&mut self) {
        let Some(next) = &self.editor.pending else {
            return;
        };
        let prev = &self.editor.history.edits;
        let delta = if next.edits.len() > prev.len() {
            next.edits.last()
        } else {
            prev.last()
        };
        let Some(delta) = delta.filter(|e| e.change.assembly()) else {
            self.side.thumbs.clear();
            return;
        };
        if self.editor.original_sizes.is_empty() {
            self.editor.original_sizes = self.sizes.clone();
        }
        let original = &self.editor.original_sizes;
        let mut sizes = original.clone();
        let mut order: Vec<_> = (0..sizes.len() as i32).collect();
        for edit in &next.edits {
            if let Change::Blank(id, size) = edit.change {
                order.insert(edit.page as usize, id);
                sizes.insert(edit.page as usize, size);
            } else if let Change::MovePages(indices) = &edit.change {
                let moved: Vec<_> = indices.iter().map(|&i| order[i as usize]).collect();
                let dims: Vec<_> = indices.iter().map(|&i| sizes[i as usize]).collect();
                let mut j = 0;
                sizes.retain(|_| {
                    let keep = indices.binary_search(&j).is_err();
                    j += 1;
                    keep
                });
                let mut i = 0;
                order.retain(|_| {
                    let keep = indices.binary_search(&i).is_err();
                    i += 1;
                    keep
                });
                let at = edit.page as usize;
                order.splice(at..at, moved);
                sizes.splice(at..at, dims);
            }
        }
        let positions: std::collections::HashMap<_, _> = order
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i as i32))
            .collect();
        let locate = |n: i32| positions.get(&self.editor.source_page(n)).copied();
        let map = |n: i32| {
            locate(n).unwrap_or_else(|| (delta.page - 1).max(0).min(order.len() as i32 - 1))
        };
        self.count = order.len() as i32;
        self.sizes = sizes;
        self.page = if next.edits.len() > prev.len() && matches!(delta.change, Change::Blank(..)) {
            delta.page
        } else {
            map(self.page)
        };
        self.side.selected = self
            .side
            .selected
            .iter()
            .copied()
            .filter_map(locate)
            .collect();
        self.side.anchor = self.side.anchor.and_then(locate);
        let mut marks = self.editor.hidden_marks.clone();
        for (i, v) in std::mem::take(&mut self.side.bookmarks) {
            marks.insert(self.editor.source_page(i), v);
        }
        marks.retain(|id, v| {
            if let Some(&n) = positions.get(id) {
                self.side.bookmarks.insert(n, v.clone());
                false
            } else {
                true
            }
        });
        for chapter in &mut self.side.chapters {
            chapter.page = chapter.page.map(map);
        }
        for n in self
            .history
            .back
            .iter_mut()
            .chain(&mut self.history.forward)
        {
            *n = map(*n);
        }
        self.side.thumbs = std::mem::take(&mut self.side.thumbs)
            .into_iter()
            .filter_map(|(n, thumb)| Some((locate(n)?, thumb)))
            .collect();
        self.editor.hidden_marks = marks;
        self.editor.source_order = order;
        self.side.jump = true;
        self.layout = Default::default();
        self.find = Default::default();
        self.properties = None;
        self.link_page = None;
        self.rename = None;
        self.editor.scan = None;
        self.editor.destination = None;
        self.editor.field_focus = None;
    }
    pub(super) fn extraction_pages(&self) -> Vec<i32> {
        if self.side.selected.is_empty() {
            vec![self.page]
        } else {
            self.side.selected.iter().copied().collect()
        }
    }
    pub(super) fn queue_extract(&mut self, path: PathBuf, pages: Vec<i32>) {
        if !self.editor.busy() {
            self.editor.save = Some((path, Some(pages)));
        }
    }
    pub(super) fn queue_export(&mut self, path: PathBuf) {
        if let Some(long_edge) = self.editor.export_size.take() {
            self.editor.export = Some(document::Export {
                page: self.page,
                rotation: self.rotation,
                long_edge,
                path,
            });
        }
    }
    pub(super) fn export_dialog(&mut self, ctx: &Context) {
        if self.editor.confirm {
            return;
        }
        let Some(edge) = &mut self.editor.export_size else {
            return;
        };
        let mut choose = false;
        let mut cancel = false;
        Modal::new(Id::unique("export page")).show(ctx, |ui| {
            ui.heading(format!("Export page {} as PNG", self.page + 1));
            let [mut w, mut h] = self.sizes[self.page as usize];
            if self.rotation % 2 != 0 {
                std::mem::swap(&mut w, &mut h);
            }
            ui.label("Long edge in pixels");
            ui.horizontal(|ui| {
                for size in [1024, 2048, 4096] {
                    ui.selectable_value(edge, size, size.to_string());
                }
            });
            let scale = *edge as f32 / w.max(h);
            ui.label(format!(
                "{} × {} px",
                (w * scale).round().max(1.),
                (h * scale).round().max(1.)
            ));
            ui.label("Includes rotation and visible PDF markup.");
            ui.weak("Uses original colours. Save PDF edits separately.");
            ui.horizontal(|ui| {
                choose = ui.button("Choose filename…").clicked();
                cancel = ui.button("Cancel").clicked() || ctx.input(|i| i.key_pressed(Key::Escape));
            });
        });
        if cancel {
            self.editor.export_size = None;
        } else if choose
            && let Some(source) = &self.path
            && let Some(path) = window::export_as(self.owner, source, self.page)
        {
            self.queue_export(path);
        }
    }
    pub(super) fn tool_actions(&mut self, ctx: &Context, action: Option<Action>) {
        if self.editor.busy() || self.editor.blocked() {
            return;
        }
        let keyboard = !(self.find.mode.is_some() && ctx.egui_wants_keyboard_input());
        let action = if ctx.input(|i| i.key_pressed(Key::Escape)) {
            Some(Action::ToolMode(Tool::Read))
        } else if keyboard && ctx.input(|i| i.key_pressed(Key::Delete)) {
            Some(Action::Delete)
        } else {
            action
        };
        match action {
            Some(Action::Signature) => {
                self.find.selection = None;
                self.find.select_mode = false;
                self.editor.signature = Some(Default::default());
            }
            Some(Action::ToolMode(Tool::Draw(Kind::Picture))) => {
                if let Some(path) = window::choose_picture(self.owner) {
                    self.find.selection = None;
                    self.find.select_mode = false;
                    self.editor.arm_picture(&path);
                }
            }
            Some(Action::ToolMode(tool)) => {
                self.editor.picture = None;
                self.editor.tool = if tool == Tool::Erase && self.editor.tool == tool {
                    Tool::Read
                } else {
                    tool
                };
                self.editor.clear_position();
                self.find.select_mode = false;
                if let Some(kind) = tool.markup() {
                    self.markup(kind)
                } else {
                    self.find.selection = None;
                }
            }
            Some(Action::Select) => {
                self.editor.tool = Tool::Read;
                self.editor.selected = None;
            }
            Some(Action::Delete) => self.editor.delete(self.rotation),
            Some(Action::Undo | Action::Redo) if keyboard => {
                let mut h = self.editor.history.clone();
                let (from, to) = if action == Some(Action::Undo) {
                    (&mut h.edits, &mut h.redo)
                } else {
                    (&mut h.redo, &mut h.edits)
                };
                if let Some(e) = from.pop() {
                    to.push(e);
                    self.editor.pending = Some(h);
                }
            }
            Some(Action::Export) => self.editor.export_size = Some(2048),
            Some(Action::Blank) => self.insert_blank(self.page),
            Some(Action::Extract) => {
                let pages = self.extraction_pages();
                if let Some(source) = &self.path
                    && let Some(path) = window::extract_as(self.owner, source, &pages)
                {
                    self.queue_extract(path, pages);
                }
            }
            Some(Action::Save) => {
                if let Some(source) = &self.path
                    && let Some(path) = window::save_as(self.owner, source)
                {
                    self.editor.queue_save(path);
                }
            }
            _ => {}
        }
    }
    pub(super) fn annotation_input(
        &mut self,
        ctx: &Context,
        hand: &Response,
        view: Rect,
        dpi: f32,
    ) -> bool {
        let tool = self.editor.tool;
        if self.editor.busy() || self.editor.blocked() {
            return true;
        }
        if tool == Tool::Read || tool.markup().is_some() {
            return false;
        }
        let at = |pt: Pos2| {
            self.pages.iter().find_map(|(&n, s)| {
                let r = self.layout.pages[n as usize].rect(view, self.scroll, self.pan, dpi);
                (s.is_some() && r.contains(pt)).then_some((n, r))
            })
        };
        if tool == Tool::Inspect
            && let Some((n, m)) = &self.editor.selected
            && (m.style.is_some() || m.kind == Kind::Picture)
            && !m.locked
        {
            let n = *n;
            let r = self.layout.pages[n as usize].rect(view, self.scroll, self.pan, dpi);
            let initial = box_rect(r, m);
            let anchor = project(r, m.anchor);
            let end = project(r, m.line_end);
            let axis = (end - anchor).normalized();
            let handle = initial.center() + (end - anchor) * 0.5 + axis * 8.;
            if hand.drag_started()
                && let Some(start) = ctx.input(|i| i.pointer.press_origin())
            {
                let resize = start.distance(handle) <= 7.;
                if resize || initial.contains(start) {
                    self.editor.drag = Some(StampDrag {
                        start,
                        resize,
                        preview: initial,
                    })
                }
            }
            if let Some(drag) = &mut self.editor.drag {
                let delta =
                    ctx.input(|i| i.pointer.latest_pos()).unwrap_or(drag.start) - drag.start;
                let mut pos = m.anchor;
                let page_width = self.sizes[n as usize][(self.rotation % 2) as usize];
                let scale = r.width() / page_width;
                let mut width = anchor.distance(end) / scale;
                let mut style = m.style;
                if drag.resize {
                    width = ((anchor.distance(end) + delta.dot(axis)) / scale)
                        .round()
                        .clamp(12., 65535.);
                    if let Some(s) = &mut style {
                        s.width = width as u16;
                        let opposite = initial.center() * 2. - end.to_vec2();
                        drag.preview = Rect::from_two_pos(opposite, anchor + axis * width * scale);
                    } else {
                        let factor = width * scale / anchor.distance(end).max(0.001);
                        let far = initial.center() * 2. - anchor.to_vec2();
                        drag.preview = Rect::from_two_pos(anchor, anchor + (far - anchor) * factor);
                    }
                } else {
                    let min = r.min - initial.min;
                    let shift = delta.clamp(min, (r.max - initial.max).max(min));
                    drag.preview = initial.translate(shift);
                    pos = local(r, anchor + shift);
                }
                if hand.drag_stopped() {
                    let change = match style {
                        Some(style) => Change::Text(Some(m.index), pos, m.contents.clone(), style),
                        None => Change::PlacePicture(m.index, pos, width),
                    };
                    self.editor.drag = None;
                    if delta.length() > 1. {
                        self.editor.add(n, self.rotation, change);
                    }
                } else if !ctx.input(|i| i.pointer.primary_down()) {
                    self.editor.drag = None;
                }
                ctx.request_repaint();
                return true;
            }
        }
        if hand.clicked()
            && let Some(pt) = hand.interact_pointer_pos()
        {
            self.editor.selected = None;
            if let Some((n, r)) = at(pt) {
                match tool {
                    Tool::Inspect | Tool::Erase => {
                        if let Some(Some(s)) = self.pages.get(&n)
                            && let Some(m) = hit(&s.marks, r, pt)
                        {
                            if tool == Tool::Inspect {
                                self.editor.selected = Some((n, m.clone()));
                            } else if m.locked {
                                self.editor.message = Some("This annotation is locked.".into());
                            } else {
                                self.editor
                                    .add(n, self.rotation, Change::Delete(m.index, m.kind));
                            }
                        }
                    }
                    Tool::Draw(Kind::Picture) => {
                        if let Some(pic) = self.editor.picture.take() {
                            self.editor
                                .add(n, self.rotation, Change::Picture(local(r, pt), pic));
                            self.editor.tool = Tool::Inspect;
                        }
                    }
                    Tool::Draw(k @ (Kind::Note | Kind::Text)) => {
                        self.editor.draft = Some(Draft {
                            page: n,
                            style: (k == Kind::Text).then_some(self.settings.text),
                            original: None,
                            position: local(r, pt),
                            rotation: self.rotation,
                            text: String::new(),
                            focus: true,
                        })
                    }
                    _ => {}
                }
            }
            ctx.request_repaint();
        }
        if tool == Tool::Draw(Kind::Ink) {
            if hand.drag_started()
                && let Some(pt) = ctx.input(|i| i.pointer.press_origin())
                && let Some((n, r)) = at(pt)
            {
                self.editor.stroke = Some((n, vec![local(r, pt)]));
            }
            if let Some((n, pts)) = &mut self.editor.stroke {
                let r = self.layout.pages[*n as usize].rect(view, self.scroll, self.pan, dpi);
                if let Some(pt) = hand.interact_pointer_pos() {
                    let v = local(r, pt);
                    if pts.last() != Some(&v) {
                        pts.push(v);
                    }
                }
            }
            if hand.drag_stopped()
                && let Some((n, pts)) = self.editor.stroke.take()
                && pts.len() >= 2
            {
                self.editor.add(
                    n,
                    self.rotation,
                    Change::Ink(pts, self.settings.paint(Kind::Ink)),
                );
            }
        }
        true
    }
    pub(super) fn finish_markup(&mut self, hand: &Response) {
        if hand.drag_stopped()
            && let Some(k) = self.editor.tool.markup()
            && !self.editor.busy()
        {
            self.markup(k);
        }
    }
    pub(super) fn draw_edits(&self, p: &Painter, n: i32, r: Rect) {
        if let Some((page, points)) = &self.editor.stroke
            && *page == n
        {
            let width = if self.rotation % 2 == 0 {
                self.sizes[n as usize][0]
            } else {
                self.sizes[n as usize][1]
            };
            let paint = self.settings.paint(Kind::Ink);
            let [red, green, blue] = paint.rgb;
            p.add(Shape::line(
                points.iter().map(|&v| project(r, v)).collect(),
                Stroke::new(
                    (paint.width * r.width() / width).max(1.),
                    Color32::from_rgba_unmultiplied(
                        red,
                        green,
                        blue,
                        (paint.opacity as f32 * 2.55).round() as u8,
                    ),
                ),
            ));
        }
        if let Some((page, m)) = &self.editor.selected
            && *page == n
        {
            let preview = self
                .editor
                .drag
                .as_ref()
                .map_or_else(|| box_rect(r, m), |d| d.preview);
            if (m.style.is_some() || m.kind == Kind::Picture) && !m.locked {
                let axis = (project(r, m.line_end) - project(r, m.anchor)).normalized();
                let handle = preview.center() + axis * preview.size() * 0.5 + axis * 8.;
                p.circle_filled(handle, 5., Color32::from_rgb(44, 129, 239));
            }
            p.rect_stroke(
                preview.expand(3.),
                2,
                Stroke::new(1.5, Color32::from_rgb(44, 129, 239)),
                StrokeKind::Middle,
            );
        }
    }
    pub(super) fn inspector(&mut self, ctx: &Context) {
        let Some((n, m)) = self.editor.selected.clone() else {
            return;
        };
        let mut open = true;
        Window::new(format!("{}  ·  Page {}", m.kind.label(), n + 1))
            .id(Id::unique("annotation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(pos2(32., 90.))
            .show(ctx, |ui| {
                ui.set_max_width(240.);
                if !m.contents.is_empty() {
                    ScrollArea::vertical().max_height(160.).show(ui, |ui| {
                        ui.label(&m.contents);
                    });
                }
                if m.style.is_some() && !m.locked {
                    ui.weak("Drag text to move. Drag the dot to wrap.");
                } else if m.kind == Kind::Picture && !m.locked {
                    ui.weak("Drag to move. Drag the dot to resize proportionally.");
                }
                if matches!(m.kind, Kind::Note | Kind::Text) && !m.locked && self.editor.deletable()
                {
                    if m.contents.chars().count() > 8000 {
                        ui.weak("Over 8,000 characters. Editing unavailable.");
                    } else if ui
                        .button(if m.style.is_some() {
                            "Edit text box"
                        } else {
                            "Edit note"
                        })
                        .clicked()
                    {
                        self.editor.draft = Some(Draft {
                            page: n,
                            rotation: self.rotation,
                            original: Some((m.index, m.contents.clone())),
                            style: m.style,
                            position: m.anchor,
                            text: m.contents.clone(),
                            focus: true,
                        });
                    }
                }
                if ui
                    .add_enabled(
                        self.editor.deletable(),
                        Button::new(if m.locked {
                            "Locked"
                        } else {
                            "Delete annotation"
                        }),
                    )
                    .clicked()
                {
                    self.editor.delete(self.rotation);
                }
            });
        if !open {
            self.editor.selected = None;
        }
    }
}
