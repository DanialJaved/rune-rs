use super::*;

// Thread-scoped request. Restore the original Windows execution state on exit.
#[derive(Default)]
pub(super) struct Power(u32);
impl Power {
    pub fn set(&mut self, active: bool) {
        use windows_sys::Win32::System::Power::*;
        unsafe {
            if active && self.0 == 0 {
                self.0 = SetThreadExecutionState(
                    ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED,
                );
            } else if !active && self.0 != 0 {
                SetThreadExecutionState(ES_CONTINUOUS | self.0);
                self.0 = 0;
            }
        }
    }
}
impl Drop for Power {
    fn drop(&mut self) {
        self.set(false);
    }
}

impl Shell {
    pub(super) fn slide(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        let screen = ui.interact(area, ui.scope_id().with("slide"), Sense::click());
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let touch_back = ctx.input(|i|i.events.iter().any(|e|matches!(e,Event::Touch{phase:TouchPhase::End,pos,..} if pos.x<area.left()+area.width()/6.)));
        let back = screen.secondary_clicked() || touch_back;
        let advance = screen.clicked() && !back;
        let chord = |k| {
            ctx.input(|i|i.events.iter().any(|e|matches!(e,Event::Key{key,modifiers,pressed:true,repeat:false,..} if *key==k && modifiers.ctrl)))
        };
        let close = chord(Key::W) || chord(Key::F4);
        if close
            || ctx.input(|i| i.viewport().close_requested())
            || key(Key::Escape)
            || key(Key::F11)
            || chord(Key::L)
            || (advance && self.page == self.count - 1)
        {
            self.presenting = false;
            self.power.set(false);
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
            self.editor.close(&ctx, close);
            self.side.jump = true;
            self.layout.key = None;
            ctx.request_repaint();
            return;
        }
        self.power
            .set(self.owner.is_some() && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)));
        if key(Key::Home) {
            self.page = 0;
        } else if key(Key::End) {
            self.page = self.count - 1;
        } else if back
            || key(Key::ArrowLeft)
            || key(Key::ArrowUp)
            || key(Key::PageUp)
            || key(Key::Backspace)
        {
            self.page = (self.page - 1).max(0);
        } else if advance
            || key(Key::ArrowRight)
            || key(Key::ArrowDown)
            || key(Key::PageDown)
            || key(Key::Space)
            || key(Key::Enter)
        {
            self.page = (self.page + 1).min(self.count - 1);
        }
        let dpi = ctx.pixels_per_point();
        if self.layout.update(
            &self.sizes,
            area.size(),
            Fit::Page,
            1.,
            self.rotation,
            dpi,
            Spread::Single,
        ) {
            self.hold_frames();
        }
        self.trim_frames((self.page - 1).max(0) as usize..(self.page + 2).min(self.count) as usize);
        self.pages.retain(|n, _| (*n - self.page).abs() <= 1);
        let p = ui.painter();
        p.rect_filled(area, 0, Color32::BLACK);
        let r = Rect::from_center_size(area.center(), self.layout.pages[self.page as usize].size);
        if !self.pages.contains_key(&self.page) {
            self.paint_frame(p, self.page, r);
        }
        match self.pages.get(&self.page) {
            Some(Some(sheet)) => {
                p.image(
                    sheet.texture.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            None if self
                .frames
                .contains_key(&self.editor.source_page(self.page)) => {}
            status => label(
                p,
                area.center(),
                if status.is_some() {
                    "Page unavailable"
                } else {
                    "Loading…"
                },
                15.,
                Color32::LIGHT_GRAY,
            ),
        }
        if self.reader.idle()
            && let Some(n) = [self.page, self.page + 1, self.page - 1]
                .into_iter()
                .find(|n| (0..self.count).contains(n) && !self.pages.contains_key(n))
        {
            self.reader.request(Job::Render(self.request(n)));
        }
    }
}
