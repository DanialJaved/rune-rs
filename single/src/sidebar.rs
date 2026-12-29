use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
pub struct Sidebar {
    pub pane: usize,
    pub selected: BTreeSet<i32>,
    pub anchor: Option<i32>,
    pub blank_after: Option<i32>,
    pub dropped: Option<(i32, i32)>,
    pub bookmarks: BTreeMap<i32, String>,
    pub bookmark_action: Option<(i32, bool)>,
    pub thumbs: HashMap<i32, Option<TextureHandle>>,
    pub chapters: Vec<document::Chapter>,
    pub jump: bool,
    pub hidden: bool,
}
fn icon(p: &Painter, c: Pos2, index: usize, color: Color32) {
    let pen = Stroke::new(1.45, color);
    let at = |x, y| c + vec2(x, y);
    match index {
        0 => {
            for x in [-4., 4.] {
                for y in [-4., 4.] {
                    p.rect_stroke(
                        Rect::from_center_size(at(x, y), Vec2::splat(5.5)),
                        1,
                        pen,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        1 => {
            for y in [-5., 0., 5.] {
                p.circle_filled(at(-6., y), 1.1, color);
                p.line_segment([at(-2., y), at(7., y)], pen);
            }
        }
        2 => {
            p.add(Shape::closed_line(
                vec![
                    at(-5., -7.),
                    at(5., -7.),
                    at(5., 7.),
                    at(0., 3.5),
                    at(-5., 7.),
                ],
                pen,
            ));
        }
        _ => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(16., 13.)),
                2,
                pen,
                StrokeKind::Middle,
            );
            p.line_segment([at(-2., -6.), at(-2., 6.)], pen);
        }
    }
}
pub fn toggle(ui: &mut Ui, palette: Palette) -> bool {
    let c = pos2(248., 17.);
    ui.painter()
        .vline(225., 9. ..=25., Stroke::new(1., palette.edge));
    let hit = button(
        ui,
        Rect::from_center_size(c, vec2(32., 26.)),
        "Toggle sidebar  ·  F9",
        palette.hover,
    );
    icon(ui.painter(), c, 3, palette.fg);
    hit
}

impl Sidebar {
    fn pick(&mut self, n: i32, page: i32, mods: Modifiers) -> Option<i32> {
        if mods.shift {
            let from = *self.anchor.get_or_insert(page);
            if !mods.ctrl {
                self.selected.clear();
            }
            self.selected.extend(from.min(n)..=from.max(n));
        } else if mods.ctrl {
            if self.selected.is_empty() {
                self.selected.insert(page);
            }
            if !self.selected.insert(n) {
                self.selected.remove(&n);
            }
            self.anchor = Some(n);
        } else {
            self.clear_selection();
            return Some(n);
        }
        if self.selected.is_empty() {
            self.anchor = None;
        }
        None
    }
    fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        t: Palette,
        page: i32,
        count: i32,
    ) -> (Option<i32>, Option<i32>) {
        let p = ui.painter().clone();
        let bottom = area.bottom() - 44.;
        p.rect_filled(area, 0, t.paper);
        p.vline(area.right(), area.y_range(), Stroke::new(1., t.edge));
        p.hline(area.x_range(), bottom, Stroke::new(1., t.edge));
        let titles = ["Thumbnails", "Chapters", "Bookmarks"];
        for (i, title) in titles.iter().enumerate() {
            let w = (area.width() - 16.) / 3.;
            let c = pos2(area.left() + 8. + w * (i as f32 + 0.5), bottom + 22.);
            let r = Rect::from_center_size(c, vec2(w - 4., 30.));
            if button(ui, r, title, t.hover) {
                self.pane = i;
                self.jump = true;
            }
            if self.pane == i {
                p.rect_filled(r, 6, t.tint);
            }
            icon(&p, c, i, if self.pane == i { t.accent } else { t.muted });
        }
        let top = area.top() + 21.;
        p.text(
            pos2(15., top),
            Align2::LEFT_CENTER,
            if self.pane == 0 && !self.selected.is_empty() {
                format!("{} selected", self.selected.len())
            } else {
                titles[self.pane].to_owned()
            },
            FontId::proportional(14.),
            t.fg,
        );
        if self.pane == 0 && !self.selected.is_empty() {
            let c = pos2(area.right() - 27., top);
            if button(
                ui,
                Rect::from_center_size(c, vec2(30., 28.)),
                "Clear page selection",
                t.hover,
            ) {
                self.clear_selection();
            }
            label(&p, c, "×", 18., t.fg);
        }
        let body = Rect::from_min_max(
            pos2(area.left() + 1., top + 21.),
            pos2(area.right() - 1., bottom - 1.),
        );
        let mut panel = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Center)),
        );
        panel.set_clip_rect(body);
        let mut select = None;
        let mut need = None;
        match self.pane {
            0 => {
                panel.spacing_mut().item_spacing.y = 0.;
                let mut scroll = ScrollArea::vertical().id_salt("pages").auto_shrink(false);
                let row = 151.;
                if self.jump && count > 0 {
                    scroll = scroll.vertical_scroll_offset(
                        (page as f32 * row - (body.height() - row) * 0.5).max(0.),
                    );
                    self.jump = false;
                }
                scroll.show_rows(&mut panel, row, count as usize, |ui, range| {
                    if self.thumbs.len() > 32 {
                        self.thumbs.retain(|n, _| range.contains(&(*n as usize)));
                    }
                    for i in range {
                        let n = i as i32;
                        let (r, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), row),
                            Sense::click_and_drag(),
                        );
                        response.widget_info(|| {
                            WidgetInfo::labeled(Role::Button, true, format!("Page {}", n + 1))
                        });
                        if (response.dragged_by(PointerButton::Primary)
                            || response.drag_stopped_by(PointerButton::Primary))
                            && let Some(pt) = response.interact_pointer_pos()
                            && body.contains(pt)
                        {
                            let at = (n + ((pt.y - r.top()) / row).round() as i32).clamp(0, count);
                            let y = (r.top() + (at - n) as f32 * row)
                                .clamp(body.top() + 2., body.bottom() - 2.);
                            ui.painter().hline(
                                body.shrink(10.).x_range(),
                                y,
                                Stroke::new(3., t.accent),
                            );
                            if response.drag_stopped() {
                                self.dropped = Some((n, at));
                            }
                        }
                        response.context_menu(|ui| {
                            if ui.button("Insert blank page after").clicked() {
                                self.blank_after = Some(n);
                                ui.close();
                            }
                        });
                        if response.clicked() {
                            select = self.pick(n, page, ui.input(|i| i.modifiers));
                        }
                        let c = pos2(body.center().x, r.center().y - 12.);
                        let p = ui.painter();
                        if self.selected.contains(&n) {
                            p.rect_filled(r.shrink2(vec2(9., 2.)), 7, t.tint);
                            let c = pos2(r.left() + 23., r.top() + 18.);
                            p.circle_filled(c, 9., t.accent);
                            p.add(Shape::line(
                                vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(4., -3.)],
                                Stroke::new(1.7, t.paper),
                            ));
                        } else if response.hovered() {
                            p.rect_filled(r.shrink2(vec2(9., 2.)), 7, t.hover);
                        }
                        match self.thumbs.get(&n) {
                            Some(Some(tex)) => {
                                let s = tex.resolution_vec2();
                                let size = s * (122. / s.x).min(109. / s.y);
                                let page_rect = Rect::from_center_size(c, size);
                                p.rect_filled(
                                    page_rect.translate(vec2(0., 1.)).expand(1.),
                                    2,
                                    Color32::from_black_alpha(30),
                                );
                                p.image(
                                    tex.id(),
                                    page_rect,
                                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                                if page == n {
                                    p.rect_stroke(
                                        page_rect.expand(4.),
                                        4,
                                        Stroke::new(2., t.accent),
                                        StrokeKind::Middle,
                                    );
                                }
                            }
                            Some(None) => label(p, c, "Unavailable", 12., t.muted),
                            None => {
                                need.get_or_insert(n);
                                label(p, c, "…", 13., t.muted);
                            }
                        }
                        label(
                            p,
                            pos2(c.x, r.bottom() - 14.),
                            &(n + 1).to_string(),
                            12.,
                            if page == n { t.accent } else { t.muted },
                        );
                    }
                });
            }
            1 => {
                if self.chapters.is_empty() {
                    label(&p, body.center(), "No embedded chapters", 12., t.muted);
                }
                let active = self
                    .chapters
                    .iter()
                    .rposition(|c| c.page.is_some_and(|n| n <= page));
                ScrollArea::vertical()
                    .id_salt("outline")
                    .show(&mut panel, |ui| {
                        ui.set_width(body.width() - 12.);
                        for (i, c) in self.chapters.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space(6. + 12. * c.depth.min(5) as f32);
                                if ui
                                    .add_enabled(
                                        c.page.is_some(),
                                        Button::selectable(active == Some(i), &c.title).wrap(),
                                    )
                                    .clicked()
                                {
                                    select = c.page
                                }
                            });
                        }
                    });
            }
            _ => {
                panel.label(
                    RichText::new("F2 to rename  ·  Ctrl+B to toggle")
                        .size(11.)
                        .color(t.muted),
                );
                if self.bookmarks.is_empty() {
                    label(&p, body.center(), "No bookmarks", 13., t.fg);
                    label(
                        &p,
                        body.center() + vec2(0., 22.),
                        "Ctrl+B to add one",
                        12.,
                        t.muted,
                    );
                }
                ScrollArea::vertical()
                    .id_salt("marks")
                    .show(&mut panel, |ui| {
                        for (&n, name) in &self.bookmarks {
                            let title = if name.is_empty() {
                                format!("Page {}", n + 1)
                            } else {
                                format!("{}   {name}", n + 1)
                            };
                            let response = ui.add(
                                Button::selectable(page == n, title)
                                    .wrap()
                                    .min_size(vec2(ui.available_width(), 30.)),
                            );
                            if response.clicked() {
                                select = Some(n);
                            }
                            if response.double_clicked() {
                                self.bookmark_action = Some((n, false));
                            }
                            response.context_menu(|ui| {
                                for (label, remove) in
                                    [("Rename…", false), ("Remove bookmark", true)]
                                {
                                    if ui.button(label).clicked() {
                                        self.bookmark_action = Some((n, remove));
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
            }
        }
        (select, need)
    }
}
