use eframe::egui::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Spread {
    #[default]
    Single,
    Facing,
    Cover,
}
impl Spread {
    pub fn row(self, n: usize, count: usize) -> std::ops::Range<usize> {
        let first = match self {
            Self::Single => return n..n + 1,
            Self::Facing => n - n % 2,
            Self::Cover if n == 0 => return 0..1,
            Self::Cover => n - (n - 1) % 2,
        };
        first..(first + 2).min(count)
    }
    pub fn adjacent(self, page: i32, count: i32, dir: i32) -> i32 {
        let row = self.row(page as usize, count as usize);
        if dir > 0 && row.end < count as usize {
            row.end as i32
        } else if dir < 0 && row.start > 0 {
            self.row(row.start - 1, count as usize).start as i32
        } else {
            page
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fit {
    #[default]
    Page,
    Width,
    Automatic,
    Fixed,
}

#[derive(Default)]
pub struct Layout {
    pub pages: Vec<Page>,
    pub max: f64,
    pub width: f32,
    pub key: Option<(Vec2, Fit, f32, i32, f32, Spread)>,
}
pub struct Page {
    pub offset: f32,
    pub row_size: Vec2,
    pub top: f64,
    pub size: Vec2,
}
impl Page {
    pub fn rect(&self, view: Rect, scroll: f64, pan: f32, dpi: f32) -> Rect {
        let min = pos2(
            view.center().x + self.offset - self.size.x * 0.5 - pan,
            view.top() + (self.top - scroll) as f32,
        );
        Rect::from_min_size((min * dpi).round() / dpi, self.size)
    }
}
impl Layout {
    pub fn update(
        &mut self,
        sizes: &[[f32; 2]],
        viewport: Vec2,
        mode: Fit,
        zoom: f32,
        rotation: i32,
        dpi: f32,
        spread: Spread,
    ) -> bool {
        let key = (viewport, mode, zoom, rotation, dpi, spread);
        if self.key == Some(key) && self.pages.len() == sizes.len() {
            return false;
        }
        self.key = Some(key);
        self.pages.clear();
        self.width = 0.;
        let mut y = 0.;
        let rotated = |[w, h]: [f32; 2]| {
            if rotation % 2 == 0 {
                vec2(w, h)
            } else {
                vec2(h, w)
            }
        };
        while self.pages.len() < sizes.len() {
            let row = spread.row(self.pages.len(), sizes.len());
            let left = rotated(sizes[row.start]);
            let right = if row.len() == 2 {
                rotated(sizes[row.start + 1])
            } else {
                Vec2::ZERO
            };
            let gap = if row.len() == 2 { 16. } else { 0. };
            let wh = vec2(left.x + gap + right.x, left.y.max(right.y));
            let fit = match mode {
                Fit::Page => (viewport.x / wh.x).min(viewport.y / wh.y),
                Fit::Width => viewport.x / wh.x,
                Fit::Automatic => (viewport.x / wh.x).min(1.),
                Fit::Fixed => 1.,
            };
            let scale = fit * zoom;
            let size = ((wh * scale * dpi).round() / dpi).max(Vec2::splat(1.));
            if self.pages.is_empty() {
                y = ((viewport.y - size.y) * 0.5).max(0.) as f64
            }
            let mut x = -size.x * 0.5;
            for n in row {
                let page = ((rotated(sizes[n]) * scale * dpi).round() / dpi).max(Vec2::splat(1.));
                self.pages.push(Page {
                    offset: x + page.x * 0.5,
                    row_size: size,
                    top: y,
                    size: page,
                });
                x += page.x + gap * scale;
            }
            self.width = self.width.max(size.x);
            y += size.y as f64 + 16.;
        }
        let pad = self
            .pages
            .last()
            .map_or(0., |p| ((viewport.y - p.row_size.y) * 0.5).max(0.));
        self.max = (y - 16. + pad as f64 - viewport.y as f64).max(0.);
        true
    }
    pub fn visible(&self, y: f64, h: f32) -> std::ops::Range<usize> {
        let start = self
            .pages
            .partition_point(|p| p.top + p.row_size.y as f64 <= y);
        let end = self.pages.partition_point(|p| p.top < y + h as f64);
        start..end
    }
    pub fn current(&self, y: f64, h: f32) -> usize {
        self.pages
            .partition_point(|p| p.top + p.row_size.y as f64 + 8. < y + h as f64 / 2.)
            .min(self.pages.len() - 1)
    }
    pub fn jump(&self, n: usize, h: f32) -> f64 {
        let p = &self.pages[n];
        (p.top - ((h - p.row_size.y) * 0.5).max(0.) as f64).clamp(0., self.max)
    }
}
#[test]
fn spreads() {
    let mut layout = Layout::default();
    let sizes = [
        [480., 680.],
        [760., 380.],
        [500., 500.],
        [400., 700.],
        [600., 300.],
    ];
    for rotation in 0..4 {
        for mode in [Spread::Facing, Spread::Cover] {
            for count in 1..=sizes.len() {
                layout.update(
                    &sizes[..count],
                    vec2(800., 640.),
                    Fit::Page,
                    1.,
                    rotation,
                    1.5,
                    mode,
                );
                for n in 0..count {
                    let row = mode.row(n, count);
                    let y = layout.jump(n, 640.);
                    assert_eq!(layout.current(y, 640.), row.start);
                    assert!(layout.visible(y, 640.).contains(&n));
                    if row.len() == 2 {
                        let a = &layout.pages[row.start];
                        let b = &layout.pages[row.start + 1];
                        assert_eq!(a.top, b.top);
                        assert!(a.offset + a.size.x / 2. < b.offset - b.size.x / 2.);
                    }
                }
            }
        }
    }
}
#[test]
fn continuous() {
    let mut l = Layout::default();
    let mut pages = vec![[480., 680.], [760., 380.], [500., 500.]];
    pages.resize(1000, [480., 680.]);
    for rot in 0..4 {
        for mode in [Fit::Page, Fit::Width, Fit::Automatic, Fit::Fixed] {
            l.update(&pages, vec2(800., 640.), mode, 1., rot, 1.5, Spread::Single);
            for n in [0, 1, 2, 998, 999] {
                let y = l.jump(n, 640.);
                assert_eq!(l.current(y, 640.), n);
                assert!(l.visible(y, 640.).contains(&n));
                assert!(l.visible(y, 640.).len() <= 3);
            }
            assert_eq!(l.visible(l.pages[1].top - 180., 640.).start, 0);
            assert!(l.visible(l.pages[1].top - 180., 640.).contains(&1));
        }
    }
}
