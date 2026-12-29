use eframe::egui::*;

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
    pub key: Option<(Vec2, Fit, f32, i32, f32)>,
}
pub struct Page {
    pub top: f64,
    pub size: Vec2,
}
impl Page {
    pub fn rect(&self, view: Rect, scroll: f64, pan: f32, dpi: f32) -> Rect {
        let min = pos2(
            view.center().x - self.size.x * 0.5 - pan,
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
    ) -> bool {
        let key = (viewport, mode, zoom, rotation, dpi);
        if self.key == Some(key) {
            return false;
        }
        self.key = Some(key);
        self.pages.clear();
        self.width = 0.;
        let mut y = 0.;
        for &[w, h] in sizes {
            let wh = if rotation % 2 == 0 {
                vec2(w, h)
            } else {
                vec2(h, w)
            };
            let fit = match mode {
                Fit::Page => (viewport.x / wh.x).min(viewport.y / wh.y),
                Fit::Width => viewport.x / wh.x,
                Fit::Automatic => (viewport.x / wh.x).min(1.),
                Fit::Fixed => 1.,
            };
            let size = ((wh * fit * zoom * dpi).round() / dpi).max(Vec2::splat(1.));
            if self.pages.is_empty() {
                y = ((viewport.y - size.y) * 0.5).max(0.) as f64
            }
            self.pages.push(Page { top: y, size });
            self.width = self.width.max(size.x);
            y += size.y as f64 + 16.;
        }
        let pad = self
            .pages
            .last()
            .map_or(0., |p| ((viewport.y - p.size.y) * 0.5).max(0.));
        self.max = (y - 16. + pad as f64 - viewport.y as f64).max(0.);
        true
    }
    pub fn visible(&self, y: f64, h: f32) -> std::ops::Range<usize> {
        let start = self.pages.partition_point(|p| p.top + p.size.y as f64 <= y);
        let end = self.pages.partition_point(|p| p.top < y + h as f64);
        start..end
    }
    pub fn current(&self, y: f64, h: f32) -> usize {
        self.pages
            .partition_point(|p| p.top + p.size.y as f64 + 8. < y + h as f64 / 2.)
            .min(self.pages.len() - 1)
    }
    pub fn jump(&self, n: usize, h: f32) -> f64 {
        let p = &self.pages[n];
        (p.top - ((h - p.size.y) * 0.5).max(0.) as f64).clamp(0., self.max)
    }
}
#[test]
fn continuous() {
    let mut l = Layout::default();
    let mut pages = vec![[480., 680.], [760., 380.], [500., 500.]];
    pages.resize(1000, [480., 680.]);
    for rot in 0..4 {
        for mode in [Fit::Page, Fit::Width, Fit::Automatic, Fit::Fixed] {
            l.update(&pages, vec2(800., 640.), mode, 1., rot, 1.5);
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
