use super::*;
use document::{Hit, Letter};

#[derive(Default)]
pub struct Find {
    pub mode: Option<Action>,
    pub query: String,
    pub number: String,
    pub next: i32,
    pub results: Vec<Hit>,
    pub index: usize,
    pub target: Option<Hit>,
    pub has_text: bool,
    pub skipped: bool,
    pub focus: bool,
    pub selection: Option<(i32, usize, usize)>,
    pub select_mode: bool,
}
impl Find {
    pub fn accept(&mut self, query: String, next: i32, hits: Vec<Hit>, text: bool, skipped: bool) {
        if self.query != query {
            return;
        }
        self.next = next;
        self.has_text |= text;
        self.skipped |= skipped;
        if self.results.is_empty() && self.mode == Some(Action::Find) {
            self.target = hits.first().copied();
        }
        self.results.extend(hits);
    }
    pub fn bar(
        &mut self,
        ui: &mut Ui,
        area: &mut Rect,
        action: Option<Action>,
        count: i32,
        t: Palette,
    ) -> Option<i32> {
        if matches!(action, Some(Action::Go | Action::Find)) {
            self.mode = action;
            self.focus = true;
            self.number.clear();
        }
        let mut jump = None;
        let mut close = ui.input(|i| i.key_pressed(Key::Escape));
        if close {
            self.selection = None;
            self.select_mode = false;
            self.target = None;
        }
        if action == Some(Action::Select) {
            self.select_mode = !self.select_mode;
            self.selection = None;
        }
        let Some(mode) = self.mode else { return None };
        let rect = Rect::from_min_size(area.min, vec2(area.width(), 38.));
        area.min.y += 38.;
        ui.painter().rect_filled(rect, 0, t.paper);
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8., 4.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 5.;
        let go = mode == Action::Go;
        let edit = if go {
            &mut self.number
        } else {
            &mut self.query
        };
        let response = row.add(
            TextEdit::singleline(edit)
                .id_salt(if go { "jump" } else { "search" })
                .hint_text(if go { "Page number" } else { "Find text" })
                .desired_width((rect.width() - 289.).clamp(72., 280.)),
        );
        if self.focus {
            response.request_focus();
            self.focus = false;
        }
        let (enter, f3, shift) = row.input(|i| {
            (
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::F3),
                i.events.iter().any(|e|matches!(e,Event::Key{key:Key::F3|Key::Enter,pressed:true,modifiers,..} if modifiers.shift)),
            )
        });
        if go {
            let value = self
                .number
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|n| (1..=count).contains(n));
            if (row
                .add_enabled(value.is_some(), Button::new("Go"))
                .clicked()
                || enter)
                && let Some(n) = value
            {
                jump = Some(n - 1);
                close = true
            }
            row.label(format!("1 – {count}"));
        } else {
            if response.changed() {
                self.next = 0;
                self.index = 0;
                self.results.clear();
                self.target = None;
                self.has_text = false;
                self.skipped = false;
            }
            let n = self.results.len();
            let prev = row
                .add_enabled(n > 0, Button::new("Prev"))
                .on_hover_text("Previous match")
                .clicked();
            let next = row
                .add_enabled(n > 0, Button::new("Next"))
                .on_hover_text("Next match")
                .clicked();
            if n > 0 && (prev || next || enter || f3) {
                self.index = if prev || ((enter || f3) && shift) {
                    (self.index + n - 1) % n
                } else {
                    (self.index + 1) % n
                };
                self.target = Some(self.results[self.index]);
            }
            if enter {
                response.request_focus()
            }
            let status = if self.query.is_empty() {
                String::new()
            } else if n > 0 {
                format!(
                    "{} / {}{}",
                    self.index + 1,
                    n,
                    if self.next < count {
                        " …"
                    } else if self.skipped {
                        " *"
                    } else {
                        ""
                    }
                )
            } else if self.next < count {
                "Searching…".into()
            } else if self.skipped {
                "Some pages unreadable".into()
            } else if !self.has_text {
                "No searchable text".into()
            } else {
                "No matches".into()
            };
            row.label(RichText::new(status).size(12.))
                .on_hover_text("An asterisk indicates unreadable pages.");
        }
        if row.button("×").on_hover_text("Close  ·  Esc").clicked() || close {
            self.mode = None;
            self.target = None;
            response.surrender_focus();
        }
        jump
    }
    pub fn mark(&self, p: &Painter, page: i32, letters: &[Letter], rect: Rect) {
        let paint = |a: usize, b: usize, color: Color32| {
            for c in letters.get(a..b).unwrap_or_default() {
                let r = glyph(c, rect);
                if r.is_positive() {
                    p.rect_filled(r.expand2(vec2(0.35, 1.)), 0, color);
                }
            }
        };
        if self.mode == Some(Action::Find) {
            let first = self.results.partition_point(|h| h.page < page);
            for (i, h) in self
                .results
                .iter()
                .enumerate()
                .skip(first)
                .take_while(|(_, h)| h.page == page)
            {
                paint(
                    h.start,
                    h.end,
                    if self.index == i {
                        Color32::from_rgba_unmultiplied(255, 132, 0, 132)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 220, 15, 104)
                    },
                );
            }
        }
        if let Some((n, a, b)) = self.selection
            && page == n
        {
            paint(
                a.min(b),
                a.max(b) + 1,
                Color32::from_rgba_unmultiplied(52, 142, 255, 110),
            );
        }
    }
}
pub fn glyph(c: &Letter, r: Rect) -> Rect {
    let [x, y, u, v] = c.bounds;
    Rect::from_min_max(
        r.min + vec2(x * r.width(), y * r.height()),
        r.min + vec2(u * r.width(), v * r.height()),
    )
}
pub fn nearest(letters: &[Letter], rect: Rect, pt: Pos2) -> Option<(usize, f32)> {
    letters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let r = glyph(c, rect);
            r.is_positive().then(|| (i, r.distance_to_pos(pt)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}
