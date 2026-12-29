use super::*;
#[derive(Default)]
pub struct History {
    pub back: Vec<i32>,
    pub forward: Vec<i32>,
}

impl History {
    fn move_to(&mut self, current: i32, forward: bool) -> Option<i32> {
        let (from, to) = if forward {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        while let Some(page) = from.pop() {
            if page != current {
                to.push(current);
                return Some(page);
            }
        }
        None
    }
}
// Transform display pixels only, including any renders already in flight.
fn display_image(size: [usize; 2], mut rgba: Vec<u8>, night: bool) -> ColorImage {
    if night {
        for pixel in rgba.chunks_exact_mut(4) {
            for channel in &mut pixel[..3] {
                *channel = 235 - (*channel as u16 * 207 / 255) as u8;
            }
        }
    }
    ColorImage::from_rgba_unmultiplied(size, &rgba)
}

#[test]
fn night_pixels() {
    let pixels = vec![255, 255, 255, 255, 0, 0, 0, 255];
    assert_eq!(
        display_image([2, 1], pixels.clone(), false).pixels(),
        [Color32::WHITE, Color32::BLACK]
    );
    assert_eq!(
        display_image([2, 1], pixels, true).pixels(),
        [Color32::from_gray(28), Color32::from_gray(235)]
    );
}

impl Shell {
    // Scroll origin, vertical travel and content width in logical pixels.
    fn scroll_limits(&self, view: Rect) -> (f64, f64, f32) {
        if !self.single_page {
            return (0., self.layout.max, self.layout.width);
        }
        let n = self.page as usize;
        let size = self.layout.pages[n].row_size;
        (
            self.layout.jump(n, view.height()),
            (size.y - view.height()).max(0.) as f64,
            size.x,
        )
    }

    pub(super) fn receive(&mut self, ctx: &Context) {
        let Some(reply) = self.reader.poll() else {
            return;
        };
        match reply {
            Ok(Output::Preview(path, raster)) => {
                if self.path.is_none() && self.settings.previews && self.recent.contains(&path) {
                    self.previews.insert(
                        path,
                        raster.map(|r| {
                            ctx.load_texture(
                                "recent",
                                display_image(r.size, r.rgba, false),
                                TextureOptions::LINEAR,
                            )
                        }),
                    );
                }
            }
            Ok(Output::Scanned(start, scan, field)) if self.editor.scan == Some(start) => {
                self.editor.scan = (field.is_none() && scan.remaining > 0).then_some(scan);
                self.editor.destination = field.map(|f| (scan.page, f));
                ctx.request_repaint();
            }
            Ok(Output::Properties(props)) => self.properties = Some(props),
            Ok(Output::Exported(export, result)) => {
                self.editor.exported(export, result);
                ctx.request_repaint();
            }
            Err(e) => self.error = Some(e),
            Ok(Output::Revised(result)) => {
                if result.is_ok() {
                    self.hold_frames();
                    self.remap_pages();
                    self.find.selection = None;
                }
                if result.is_ok()
                    && let Some(style) = self.editor.submitted_style()
                {
                    self.remember_text(style);
                }
                self.editor.revised(result);
                ctx.request_repaint();
            }
            Ok(Output::Saved(path, result)) => {
                self.editor.saved(path, result);
                ctx.request_repaint();
            }
            Ok(Output::Opened(info)) => {
                self.frames.clear();
                self.pages.clear();
                self.layout = Default::default();
                self.properties = None;
                self.history = Default::default();
                self.sizes = info.sizes;
                self.count = self.sizes.len() as i32;
                self.restore_bookmarks();
                self.remember_open();
                self.side.chapters = info.chapters;
            }
            Ok(Output::Painted(req, result)) if req.rotation == self.rotation => {
                if req.thumbnail {
                    self.side.thumbs.insert(
                        req.page,
                        result.ok().map(|r| {
                            ctx.load_texture(
                                "thumbnail",
                                display_image(r.size, r.rgba, self.night),
                                TextureOptions::LINEAR,
                            )
                        }),
                    );
                } else if self.layout.key.is_some() && self.request(req.page) == req {
                    self.frames.remove(&self.editor.source_page(req.page));
                    self.pages.insert(
                        req.page,
                        result.ok().map(|r| Sheet {
                            fields: r.fields,
                            links: r.links,
                            texture: ctx.load_texture(
                                "page",
                                display_image(r.size, r.rgba, self.night),
                                TextureOptions::LINEAR,
                            ),
                            marks: r.marks,
                            letters: r.letters,
                        }),
                    );
                }
            }
            Ok(Output::Found {
                query,
                case_sensitive,
                start,
                next,
                hits,
                has_text,
                skipped,
            }) if case_sensitive == self.find.case_sensitive && start == self.find.next => {
                self.find.accept(query, next, hits, has_text, skipped)
            }
            _ => {}
        }
    }
    pub(super) fn hold_frames(&mut self) {
        for (n, sheet) in self.pages.drain() {
            if let Some(s) = sheet {
                self.frames.insert(self.editor.source_page(n), s.texture);
            }
        }
    }
    pub(super) fn trim_frames(&mut self, near: std::ops::Range<usize>) {
        if self.frames.is_empty() {
            return;
        }
        let ids: std::collections::HashSet<_> =
            near.map(|i| self.editor.source_page(i as i32)).collect();
        self.frames.retain(|id, _| ids.contains(id));
    }
    pub(super) fn paint_frame(&mut self, p: &Painter, page: i32, r: Rect) -> bool {
        if let Some(texture) = self.frames.get(&self.editor.source_page(page)) {
            p.image(
                texture.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
            self.fallback_draws += 1;
            true
        } else {
            false
        }
    }
    pub(super) fn request(&self, page: i32) -> Request {
        let size = self.layout.pages[page as usize].size * self.layout.key.unwrap().4;
        Request {
            path: self.path.clone().unwrap(),
            page,
            rotation: self.rotation,
            thumbnail: false,
            bounds: [size.x.round() as u32, size.y.round() as u32],
        }
    }
    pub(super) fn reading(
        &mut self,
        ui: &mut Ui,
        t: Palette,
        mut canvas: Rect,
        mut action: Option<Action>,
    ) {
        let ctx = ui.ctx().clone();
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let dpi = ctx.pixels_per_point();
        let old = self.page;
        if let Some(Action::Jump(n)) = action {
            self.page = n;
        }
        if action == Some(Action::Facing) {
            self.spread = if self.spread == Spread::Single {
                Spread::Facing
            } else {
                Spread::Single
            };
        }
        if action == Some(Action::Cover) {
            self.spread = if self.spread == Spread::Cover {
                Spread::Facing
            } else {
                Spread::Cover
            };
        }
        if let Some(page) = self.link_page.take() {
            self.page = page;
            self.find.target = None;
        }
        if action == Some(Action::Night) {
            self.night = !self.night;
            self.frames.clear();
            self.pages.clear();
            self.side.thumbs.clear();
        }
        if action == Some(Action::ToggleLayout) {
            self.single_page = !self.single_page;
            self.last_wheel = None;
        }
        let mut need = None;
        let mut picked = false;
        let results = self.find.mode == Some(Action::Find) && self.find.list;
        if !self.side.hidden
            && !results
            && !(self.find.mode == Some(Action::Find) && canvas.width() < 720.)
        {
            let width = (canvas.width() * 0.21).clamp(164., 212.);
            let panel = Rect::from_min_size(canvas.min, vec2(width, canvas.height()));
            let (select, missing) = self.side.draw(ui, panel, t, self.page, self.count);
            if let Some(n) = self.side.blank_after.take() {
                self.insert_blank(n);
            }
            if let Some((n, at)) = self.side.dropped.take() {
                self.drop_pages(n, at);
            }
            if let Some((n, remove)) = self.side.bookmark_action.take() {
                if remove {
                    self.set_bookmark(n, None);
                } else if let Some(text) = self.side.bookmarks.get(&n) {
                    self.rename = Some((n, text.clone()));
                    ctx.request_repaint();
                }
            }
            need = missing;
            if let Some(n) = select {
                self.page = n;
                picked = true;
            }
            canvas.min.x = panel.right() + 1.;
        }

        let goto = self.find.bar(ui, &mut canvas, action, self.count, t);
        if results && self.find.mode == Some(Action::Find) {
            self.find.panel(ui, &mut canvas, t);
        }
        if let Some(n) = goto {
            self.page = n
        }
        let mut view = canvas.shrink(16.);
        view.max.y -= 44.;
        action = self.controls(ui, t, canvas).or(action);
        let reading = !self.editor.blocked()
            && self.palette.is_none()
            && self.rename.is_none()
            && !Popup::is_any_open(&ctx)
            && self.dialog.is_none()
            && self.notice.is_none();
        let keyboard = reading && !(self.find.mode.is_some() && ctx.egui_wants_keyboard_input());
        let over_canvas =
            reading && ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| canvas.contains(p)));
        let mut wheel = if over_canvas {
            ctx.input(|i| i.smooth_scroll_delta())
        } else {
            Vec2::ZERO
        };
        if keyboard && key(Key::F) && action.is_none() {
            action = Some(if self.fit != Fit::Page || self.zoom != 1. {
                Action::FitPage
            } else {
                Action::FitWidth
            })
        }
        let before = (self.fit, self.zoom, self.rotation);
        let gesture = if over_canvas {
            ctx.input(|i| i.zoom_delta())
        } else {
            1.
        };
        match action {
            Some(Action::FitPage | Action::FitWidth | Action::AutoZoom) => {
                self.fit = match action {
                    Some(Action::FitWidth) => Fit::Width,
                    Some(Action::AutoZoom) => Fit::Automatic,
                    _ => Fit::Page,
                };
                self.zoom = 1.;
            }
            Some(Action::Preset(percent)) => {
                self.fit = Fit::Fixed;
                self.zoom = percent as f32 / 100.;
            }
            Some(Action::Right) => self.rotation = (self.rotation + 1) % 4,
            Some(Action::Left) => self.rotation = (self.rotation + 3) % 4,
            Some(Action::ZoomIn) => self.zoom = (self.zoom * 1.25).min(5.),
            Some(Action::ZoomOut) => self.zoom = (self.zoom / 1.25).max(0.25),
            None if gesture != 1. => {
                self.zoom = (self.zoom * gesture).clamp(0.25, 5.);
                wheel = Vec2::ZERO;
            }
            _ => {}
        }
        let navigating = matches!(action, Some(Action::Back | Action::Forward));
        if navigating {
            self.find.target = None;
            if let Some(page) = self.history.move_to(old, action == Some(Action::Forward)) {
                self.page = page;
            }
        } else if keyboard {
            if self.settings.vim && action.is_none() {
                self.vim_keys(&ctx);
            }
            if action == Some(Action::SelectPage) {
                self.find.selection = self
                    .pages
                    .get(&self.page)
                    .and_then(Option::as_ref)
                    .and_then(|sheet| sheet.letters.len().checked_sub(1))
                    .map(|last| (self.page, 0, last));
            }
            if key(Key::ArrowLeft) {
                self.page = self.spread.adjacent(self.page, self.count, -1);
            }
            if key(Key::ArrowRight) {
                self.page = self.spread.adjacent(self.page, self.count, 1);
            }
            let turn = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Key {
                        key: key @ (Key::Space | Key::PageUp | Key::PageDown),
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = turn {
                let dir = if key == Key::PageUp || (key == Key::Space && m.shift) {
                    -1
                } else {
                    1
                };
                if key != Key::Space && m.shift {
                    self.page += dir * 10;
                } else if key != Key::Space && (m.ctrl || self.single_page) {
                    self.page = self.spread.adjacent(self.page, self.count, dir);
                } else {
                    let (origin, span, _) = if self.layout.pages.is_empty() {
                        (0., 0., 0.)
                    } else {
                        self.scroll_limits(view)
                    };
                    if self.single_page
                        && ((dir > 0 && self.scroll >= origin + span)
                            || (dir < 0 && self.scroll <= origin))
                    {
                        self.page = self.spread.adjacent(self.page, self.count, dir);
                    } else {
                        self.scroll += dir as f64 * view.height() as f64 * 0.9;
                    }
                }
            }
            if key(Key::Home) {
                self.page = 0;
            }
            if key(Key::End) {
                self.page = self.count - 1;
            }

            if key(Key::ArrowDown) {
                self.scroll += 48.;
            }
            if key(Key::ArrowUp) {
                self.scroll -= 48.;
            }
        }
        if before.2 != self.rotation {
            self.frames.clear();
            self.pages.clear();
            self.side.thumbs.clear();
            self.editor.clear_position();
        }
        if let Some(hit) = &self.find.target {
            self.page = hit.page
        }
        self.page = self.page.clamp(0, self.count - 1);
        if self.page != old && !navigating {
            if self.history.back.len() >= 256 {
                self.history.back.remove(0);
            }
            if self.history.back.last() != Some(&old) {
                self.history.back.push(old);
            }
            self.history.forward.clear();
        }
        // Store a normalized point on the old page, then project it into the
        // new layout. Keyboard zoom uses the centre and gestures use the pointer.
        let anchor = if old == self.page
            && before.2 == self.rotation
            && (gesture != 1.
                || matches!(
                    action,
                    Some(Action::Preset(_) | Action::ZoomIn | Action::ZoomOut)
                )) {
            let at = if gesture != 1. {
                ctx.input(|i| i.pointer.hover_pos())
                    .unwrap_or(view.center())
            } else {
                view.center()
            };
            self.layout.pages.get(old as usize).map(|p| {
                let r = p.rect(view, self.scroll, self.pan, dpi);
                (at, (at - r.min) / r.size())
            })
        } else {
            None
        };
        let changed = self.layout.update(
            &self.sizes,
            view.size(),
            self.fit,
            self.zoom,
            self.rotation,
            dpi,
            self.spread,
        );
        if changed {
            self.hold_frames();
            self.pan = 0.;
        }
        let mut jump = changed
            || old != self.page
            || picked
            || goto.is_some()
            || keyboard && (key(Key::Home) || key(Key::End));
        // Keep document coordinates for selection, search and switching layouts.
        let mut backwards = false;
        if self.single_page && over_canvas && gesture == 1. && !jump && self.find.target.is_none() {
            // Only a new gesture at an edge turns a page, never the smooth scroll tail.
            if let Some((time, delta)) = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::MouseWheel { delta, .. } if delta.y != 0. => Some((i.time, delta.y)),
                    _ => None,
                })
            }) {
                let fresh = self
                    .last_wheel
                    .replace(time)
                    .is_none_or(|last| time - last > 0.18);
                let (top, span, _) = self.scroll_limits(view);
                let dir = if delta < 0. { 1 } else { -1 };
                let next = self.spread.adjacent(self.page, self.count, dir);
                if fresh && delta < 0. && self.scroll >= top + span && next != self.page {
                    self.page = next;
                    jump = true;
                } else if fresh && delta > 0. && self.scroll <= top && next != self.page {
                    self.page = next;
                    backwards = true;
                    jump = true;
                }
            }
        }
        let hand = ui.interact(view, ui.scope_id().with("hand"), Sense::click_and_drag());
        let forms = self.editor.tool == editor::Tool::Read
            && !self.find.select_mode
            && self.find.mode.is_none();
        if !forms || hand.clicked() || hand.drag_started() || self.page != old || key(Key::Escape) {
            self.editor.field_focus = None;
            self.editor.scan = None;
            self.editor.destination = None;
        }
        if !keyboard || self.editor.busy() || action.is_some() || wheel != Vec2::ZERO || changed {
            self.editor.scan = None;
            self.editor.destination = None;
        }
        let mut target = self.editor.destination.take();
        if let Some((page, _)) = &target {
            self.page = *page;
            jump = true;
        }
        let (origin, span, width) = self.scroll_limits(view);
        if jump {
            self.scroll = self.layout.jump(self.page as usize, view.height());
            if backwards {
                self.scroll += span;
            }
            if self.single_page {
                wheel = Vec2::ZERO;
                self.pan = 0.;
            }
        }
        if jump && self.spread != Spread::Single {
            let p = &self.layout.pages[self.page as usize];
            let limit = ((p.row_size.x - view.width()) * 0.5).max(0.);
            self.pan = p.offset.clamp(-limit, limit);
        }
        if let Some(fraction) = self.resume.take() {
            self.scroll += fraction
                * (self.layout.pages[self.page as usize].row_size.y - view.height()).max(0.) as f64;
        }
        if changed && let Some((at, fraction)) = anchor {
            let p = &self.layout.pages[self.page as usize];
            self.scroll = p.top + (fraction.y * p.size.y - (at.y - view.top())) as f64;
            self.pan = p.offset + (fraction.x - 0.5) * p.size.x - (at.x - view.center().x);
        }
        if let Some(hit) = &self.find.target {
            if let Some(Some(sheet)) = self.pages.get(&hit.page) {
                if let Some(letter) = sheet.letters.get(hit.start) {
                    let page = &self.layout.pages[hit.page as usize];
                    let [x, y, _, _] = letter.bounds;
                    if page.row_size.y > view.height() {
                        self.scroll = page.top + (page.size.y * y - view.height() * 0.4) as f64;
                    }
                    let max = ((page.row_size.x - view.width()) / 2.).max(0.);
                    self.pan = (page.offset + (x - 0.5) * page.size.x).clamp(-max, max);
                }
                self.find.target = None;
            } else if self.pages.contains_key(&hit.page) {
                self.find.target = None;
            }
        }
        if keyboard
            && forms
            && !self.editor.busy()
            && target.is_none()
            && self.editor.scan.is_none()
            && action.is_none()
            && let Some(Some(sheet)) = self.pages.get(&self.page)
        {
            let focus = self
                .editor
                .field_focus
                .filter(|(page, _)| *page == self.page)
                .map(|(_, i)| i);
            let back = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F6));
            if back || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F6)) {
                let mut fields = sheet.fields.iter().filter(|f| {
                    !f.locked && focus.is_none_or(|i| if back { f.index < i } else { f.index > i })
                });
                let field = if back {
                    fields.next_back()
                } else {
                    fields.next()
                };
                if let Some(field) = field {
                    target = Some((self.page, field.clone()));
                } else {
                    self.editor.scan = Some(document::FieldScan {
                        page: self.page,
                        step: if back { -1 } else { 1 },
                        remaining: self.count,
                        count: self.count,
                        rotation: self.rotation,
                    });
                }
            } else if let Some(field) = sheet
                .fields
                .iter()
                .find(|a| !a.locked && Some(a.index) == focus)
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            {
                self.editor.activate_field(self.page, field);
                ctx.request_repaint();
            }
        }
        if let Some((n, field)) = target {
            self.editor.field_focus = Some((n, field.index));
            let [a, b, c, d] = field.bounds;
            let page = &self.layout.pages[n as usize];
            if page.row_size.y > view.height() {
                self.scroll = page.top + ((b + d) * 0.5 * page.size.y - view.height() * 0.5) as f64;
            }
            self.pan = page.offset + ((a + c) * 0.5 - 0.5) * page.size.x;
            ctx.request_repaint();
        }
        let captured = self.annotation_input(&ctx, &hand, view, dpi);
        let mut drag = if captured || self.editor.tool != editor::Tool::Read {
            Vec2::ZERO
        } else {
            hand.drag_delta()
        };
        if !captured {
            if hand.clicked() {
                self.find.selection = None;
            }
            if hand.drag_started() {
                self.find.selection = None;
                if let Some(pt) = ctx.input(|i| i.pointer.press_origin()) {
                    for (&n, sheet) in &self.pages {
                        let Some(sheet) = sheet else { continue };
                        let r =
                            self.layout.pages[n as usize].rect(view, self.scroll, self.pan, dpi);
                        if r.contains(pt)
                            && let Some((i, d)) = find::nearest(&sheet.letters, r, pt)
                            && (d <= 5. || self.find.select_mode)
                        {
                            self.find.selection = Some((n, i, i));
                            break;
                        }
                    }
                }
            }
            if hand.dragged()
                && let Some((n, _, end)) = &mut self.find.selection
            {
                drag = Vec2::ZERO;
                let r = self.layout.pages[*n as usize].rect(view, self.scroll, self.pan, dpi);
                if let Some(Some(sheet)) = self.pages.get(n)
                    && let Some(pt) = hand.interact_pointer_pos()
                    && let Some((i, _)) = find::nearest(&sheet.letters, r, pt)
                {
                    *end = i;
                }
            }
            self.finish_markup(&hand);
        }
        if keyboard
            && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)))
            && let Some((n, a, b)) = self.find.selection
            && let Some(Some(sheet)) = self.pages.get(&n)
        {
            ctx.copy_text(
                sheet
                    .letters
                    .iter()
                    .skip(a.min(b))
                    .take(a.abs_diff(b) + 1)
                    .map(|l| l.value)
                    .collect(),
            );
        }
        self.scroll -= (wheel.y + drag.y) as f64;
        let dx = ((width - view.width()) * 0.5).max(0.);
        self.pan = (self.pan - wheel.x - drag.x).clamp(-dx, dx);
        self.scroll = self.scroll.clamp(origin, origin + span);
        if span > 0. {
            let track = Rect::from_min_size(
                pos2(canvas.right() - 12., view.top()),
                vec2(11., view.height()),
            );
            let height = (view.height() / (1. + (span / view.height() as f64) as f32)).max(25.);
            let range = track.height() - height;
            let response = ui.interact(
                track,
                ui.scope_id().with("scrollbar"),
                Sense::click_and_drag(),
            );
            if (response.clicked() || response.dragged())
                && let Some(pt) = response.interact_pointer_pos()
            {
                self.scroll = ((pt.y - track.top() - height * 0.5) / range).clamp(0., 1.) as f64
                    * span
                    + origin;
            }
            let y = track.top() + range * ((self.scroll - origin) / span) as f32;
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(track.left() + 2., y), vec2(6., height)),
                3,
                t.muted.gamma_multiply(0.65),
            );
        }
        if !self.single_page {
            let current = self.layout.current(self.scroll, view.height());
            if !self
                .spread
                .row(current, self.count as usize)
                .contains(&(self.page as usize))
            {
                self.page = current as i32;
            }
        }
        if self.spread != Spread::Single
            && hand.clicked()
            && let Some(pt) = hand.interact_pointer_pos()
        {
            for n in self.spread.row(self.page as usize, self.count as usize) {
                if self.layout.pages[n]
                    .rect(view, self.scroll, self.pan, dpi)
                    .contains(pt)
                {
                    self.page = n as i32;
                }
            }
        }
        if self.page != old {
            self.editor.field_focus = self.editor.field_focus.filter(|(n, _)| *n == self.page);
            self.editor.scan = None;
            self.side.jump = !picked;
            ctx.request_repaint();
        }

        let range = if self.single_page {
            self.spread.row(self.page as usize, self.count as usize)
        } else {
            self.layout.visible(self.scroll, view.height())
        };
        // A short reverse pan should reuse the page just outside the viewport.
        let near = range.start.saturating_sub(1)..(range.end + 1).min(self.count as usize);
        self.pages.retain(|n, s| {
            if range.contains(&(*n as usize)) {
                return true;
            }
            if near.contains(&(*n as usize))
                && let Some(sheet) = s
                && sheet.texture.byte_size() <= 12 * 1024 * 1024
            {
                self.frames
                    .insert(self.editor.source_page(*n), sheet.texture.clone());
            }
            false
        });
        self.trim_frames(near);
        let p = ui.painter().with_clip_rect(view);
        let mut missing = None;
        let mut cursor = if self.find.select_mode {
            CursorIcon::Text
        } else {
            CursorIcon::Grab
        };
        for n in range {
            let r = self.layout.pages[n].rect(view, self.scroll, self.pan, dpi);
            let page = n as i32;
            match self.pages.get(&page) {
                Some(Some(sheet)) => {
                    p.image(
                        sheet.texture.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    self.find.mark(&p, page, &sheet.letters, r);
                    self.draw_edits(&p, page, r);
                    if reading
                        && self.editor.tool == editor::Tool::Erase
                        && !self.editor.busy()
                        && let Some(pt) = hand.hover_pos()
                        && r.contains(pt)
                    {
                        editor::erase_preview(&p, &sheet.marks, r, pt);
                    }
                    if let Some(pt) = hand.hover_pos()
                        && r.contains(pt)
                        && find::nearest(&sheet.letters, r, pt).is_some_and(|(_, d)| d <= 5.)
                    {
                        cursor = CursorIcon::Text;
                    }
                    let mut on_field = false;
                    if reading && !self.find.select_mode && self.editor.tool == editor::Tool::Read {
                        for field in sheet.fields.iter().rev().filter(|a| !a.locked) {
                            let [a, b, c, d] = field.bounds;
                            let area = Rect::from_min_max(
                                r.min + vec2(a, b) * r.size(),
                                r.min + vec2(c, d) * r.size(),
                            )
                            .intersect(r);
                            if self.editor.field_focus == Some((page, field.index)) {
                                p.rect_stroke(
                                    area.expand(3.),
                                    3.,
                                    Stroke::new(4., Color32::WHITE),
                                    StrokeKind::Middle,
                                );
                                p.rect_stroke(
                                    area.expand(3.),
                                    3.,
                                    Stroke::new(2., Color32::from_rgb(0, 81, 174)),
                                    StrokeKind::Middle,
                                );
                            }
                            let hovered = !on_field
                                && hand
                                    .hover_pos()
                                    .or_else(|| hand.interact_pointer_pos())
                                    .is_some_and(|pt| area.contains(pt));
                            p.rect_stroke(
                                area,
                                2.,
                                Stroke::new(
                                    if hovered { 2. } else { 1. },
                                    Color32::from_rgba_unmultiplied(
                                        35,
                                        128,
                                        220,
                                        if hovered { 230 } else { 120 },
                                    ),
                                ),
                                StrokeKind::Inside,
                            );
                            if hovered {
                                on_field = true;
                                cursor = CursorIcon::PointingHand;
                                if hand.clicked() {
                                    self.editor.activate_field(page, field);
                                    ctx.request_repaint();
                                }
                            }
                        }
                    }
                    self.editor.locate_field(page, r, view, self.rotation);
                    if reading
                        && !on_field
                        && !self.find.select_mode
                        && self.editor.tool == editor::Tool::Read
                        && let Some(pt) = hand.hover_pos().or_else(|| hand.interact_pointer_pos())
                        && r.contains(pt)
                        && let Some(link) = sheet.links.iter().find(|link| {
                            let [a, b, c, d] = link.bounds;
                            Rect::from_min_max(
                                r.min + vec2(a, b) * r.size(),
                                r.min + vec2(c, d) * r.size(),
                            )
                            .contains(pt)
                        })
                    {
                        cursor = CursorIcon::PointingHand;
                        if hand.clicked() {
                            match &link.target {
                                document::Destination::Page(n) => self.link_page = Some(*n),
                                document::Destination::Web(url) => {
                                    self.editor.web = Some(url.clone())
                                }
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                fail => {
                    let pending = fail.is_none();
                    if pending && self.paint_frame(&p, page, r) {
                        if missing.is_none() || page == self.page {
                            missing = Some(page);
                        }
                        continue;
                    }
                    p.rect_filled(
                        r,
                        0,
                        if self.night {
                            Color32::from_gray(28)
                        } else {
                            t.paper
                        },
                    );
                    let text = if pending {
                        if missing.is_none() || page == self.page {
                            missing = Some(page)
                        }
                        "Loading…"
                    } else {
                        "Page unavailable"
                    };
                    label(&p, r.center(), text, 13., t.muted);
                }
            }
        }
        hand.on_hover_cursor(match self.editor.tool {
            editor::Tool::Read => cursor,
            editor::Tool::Inspect => CursorIcon::PointingHand,
            editor::Tool::Erase => CursorIcon::Crosshair,
            editor::Tool::Draw(
                document::Kind::Ink
                | document::Kind::Note
                | document::Kind::Text
                | document::Kind::Picture,
            ) => CursorIcon::Crosshair,
            _ => CursorIcon::Text,
        });
        self.editor.schedule(&mut self.reader);
        if self.reader.idle() {
            if let Some(n) = missing {
                self.reader.request(Job::Render(self.request(n)));
            } else if let Some(scan) = self.editor.scan {
                self.reader.request(Job::Scan(scan));
            } else if let Some(n) = need {
                self.reader.request(Job::Render(Request {
                    thumbnail: true,
                    bounds: [244, 218],
                    ..self.request(n)
                }));
            } else if self.find.mode == Some(Action::Find)
                && !self.find.query.is_empty()
                && self.find.next < self.count
            {
                let start = self.find.next;
                self.reader.request(Job::Find {
                    query: self.find.query.clone(),
                    case_sensitive: self.find.case_sensitive,
                    start,
                    end: (start + 8).min(self.count),
                });
            }
        }
    }
}
