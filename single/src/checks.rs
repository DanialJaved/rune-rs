//! Exercise the real reader UI without needing a window or the OS clipboard.
use super::*;
use eframe::{App, egui_wgpu, wgpu};

struct TestReader {
    app: Shell,
    ctx: Context,
    frame: eframe::Frame,
    output: FullOutput,
}
fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    }
}
fn mouse(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}
impl Drop for TestReader {
    fn drop(&mut self) {
        self.output.textures_delta.clear();
    }
}
impl TestReader {
    fn new(path: &str) -> Self {
        let ctx = Context::default();
        ctx.set_theme(Theme::Dark);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut app = Shell::new(ctx.clone(), None);
        app.path = Some(path.into());
        Self {
            app,
            ctx,
            frame: eframe::Frame::_new_kittest(),
            output: Default::default(),
        }
    }
    fn step(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 760.))),
            events,
            ..Default::default()
        };
        let result = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, &mut self.frame));
        self.output.append(result);
        assert!(self.app.error.is_none(), "{:?}", self.app.error);
    }
    fn settle(&mut self) {
        // Debug PNG compression can take several seconds on a busy machine.
        for _ in 0..2000 {
            self.step(vec![]);
            if self.app.reader.idle() {
                self.step(vec![]);
                if self.app.reader.idle() {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("reader did not settle")
    }
    fn press(&mut self, k: Key, m: Modifiers) {
        self.step(vec![key(k, m)]);
        self.step(vec![Event::Key {
            key: k,
            modifiers: m,
            physical_key: None,
            pressed: false,
            repeat: false,
        }]);
        self.settle();
    }
    fn capture(&self, name: &str) {
        if std::env::var_os("RUNE_TEST_CAPTURES").is_none() {
            return;
        }
        let gpu = wgpu::Instance::default();
        let adapter = pollster::block_on(gpu.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = egui_wgpu::Renderer::new(&device, format, Default::default());
        let size = wgpu::Extent3d {
            width: 1024,
            height: 760,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [1024, 760],
            pixels_per_point: 1.,
        };
        let jobs = self.ctx.tessellate(self.output.shapes.clone(), 1.);
        for (id, delta) in &self.output.textures_delta.set {
            for part in delta {
                renderer.update_texture(&device, &queue, *id, part);
            }
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        let commands = renderer.update_buffers(&device, &queue, &mut encoder, &jobs, &screen);
        let view = texture.create_view(&Default::default());
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });
        {
            let mut pass = pass.forget_lifetime();
            renderer.render(&mut pass, &jobs, &screen);
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 4096 * 760,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4096),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit(commands.into_iter().chain([encoder.finish()]));
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let pixels = buffer.slice(..).get_mapped_range().unwrap();
        let mut png = png::Encoder::new(
            std::fs::File::create(format!("target/{name}.png")).unwrap(),
            1024,
            760,
        );
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
}

#[cfg_attr(test, test)]
pub(super) fn reading_flow() {
    let mut r = TestReader::new("fixtures/Coastal Notes.pdf");
    // Match production isolation: a second process gets a separate PDFium
    // instance and the same source while this process holds unsaved edits.
    if let Ok(id) = std::env::var("RUNE_TEST_SECOND_WINDOW") {
        let root = PathBuf::from(format!("target/session-{}", id.parse::<u128>().unwrap()));
        let (window, first) = session::Session::join(&root).unwrap();
        assert!(!first);
        window
            .register(&recent::entry(
                &root,
                std::path::Path::new("fixtures/NoText.pdf"),
            ))
            .unwrap();
        r.settle();
        assert!(r.app.pages[&0].as_ref().unwrap().marks.is_empty());
        r.press(Key::ArrowRight, Modifiers::NONE);
        r.press(Key::R, Modifiers::CTRL);
        r.press(Key::Equals, Modifiers::CTRL);
        assert_eq!((r.app.page, r.app.rotation, r.app.zoom), (1, 1, 1.25));
        let export = PathBuf::from(format!(
            "target/m04-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let shortcut = Modifiers::CTRL | Modifiers::SHIFT;
        r.press(Key::E, shortcut);
        assert!(r.app.editor.blocked());
        // Let the modal finish fading in and exercise the size selector.
        for _ in 0..15 {
            r.step(vec![]);
        }
        let small = pos2(398., 362.);
        r.step(vec![Event::PointerMoved(small)]);
        r.step(vec![mouse(small, true)]);
        r.step(vec![mouse(small, false)]);
        r.step(vec![Event::PointerMoved(pos2(700., 480.))]);
        r.capture("m04-export-dialog");
        r.press(Key::Escape, Modifiers::NONE);
        assert!(!r.app.editor.blocked() && !r.app.editor.busy());
        let decode = |path: &PathBuf| {
            let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
            let mut reader = png::Decoder::new(file).read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!((info.width, info.height), (1024, 2048));
            assert_eq!(info.color_type, png::ColorType::Rgba);
            pixels
        };
        r.press(Key::E, shortcut);
        r.app.queue_export(export.clone());
        r.settle();
        let clean = decode(&export);
        assert!(!r.app.editor.dirty());
        r.press(Key::Escape, Modifiers::NONE);
        r.press(Key::E, Modifiers::CTRL);
        let start = pos2(600., 242.);
        r.step(vec![Event::PointerMoved(start)]);
        r.step(vec![mouse(start, true)]);
        r.step(vec![Event::PointerMoved(pos2(650., 298.))]);
        r.step(vec![mouse(pos2(650., 298.), false)]);
        r.settle();
        let bounds = r.app.pages[&1].as_ref().unwrap().marks[0].bounds;
        r.press(Key::F11, Modifiers::NONE);
        assert!(r.app.fullscreen);
        r.press(Key::L, Modifiers::CTRL);
        assert!(r.app.presenting);
        r.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(r.app.page, 2);
        r.capture("m06-slide");
        r.press(Key::Escape, Modifiers::NONE);
        assert!(r.app.fullscreen && !r.app.presenting && r.app.editor.dirty());
        assert_eq!((r.app.page, r.app.rotation, r.app.zoom), (2, 1, 1.25));
        r.press(Key::F11, Modifiers::NONE);
        r.press(Key::L, Modifiers::CTRL);
        r.press(Key::End, Modifiers::NONE);
        r.click(pos2(500., 300.));
        assert!(!r.app.presenting && !r.app.fullscreen);
        r.press(Key::Home, Modifiers::NONE);
        r.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(r.app.page, 1);
        r.press(Key::I, Modifiers::CTRL);
        let ink = export.with_extension("ink.png");
        r.press(Key::E, shortcut);
        r.app.queue_export(ink.clone());
        r.settle();
        let marked = decode(&ink);
        let changed = clean
            .chunks_exact(4)
            .zip(marked.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            (10..100_000).contains(&changed),
            "Unexpected ink area {changed}"
        );
        assert!(r.app.editor.dirty() && r.app.night);
        r.press(Key::Escape, Modifiers::NONE);
        r.press(Key::E, shortcut);
        r.app.queue_export(export.clone());
        r.settle();
        assert!(r.app.editor.blocked() && r.app.editor.dirty());
        assert_eq!(decode(&export), clean);
        r.press(Key::Escape, Modifiers::NONE);
        r.press(Key::I, Modifiers::CTRL);
        let copy = PathBuf::from(format!(
            "target/rotated-{}-{}.pdf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let extracted = copy.with_extension("pages.pdf");
        assert_eq!(r.app.extraction_pages(), vec![1]);
        r.app.side.selected = [1, 3].into();
        r.app
            .queue_extract(extracted.clone(), r.app.extraction_pages());
        r.settle();
        assert!(extracted.is_file() && r.app.editor.dirty() && r.app.editor.can_undo());
        assert_eq!(r.app.side.selected, [1, 3].into());
        r.capture("m32-extracted");
        r.press(Key::Escape, Modifiers::NONE);
        r.app.editor.queue_save(copy.clone());
        r.settle();
        assert!(!r.app.editor.dirty());
        r.app.path = Some(copy);
        r.app.count = 0;
        r.app.pages.clear();
        r.app.side = Default::default();
        r.app.editor = Default::default();
        r.settle();
        let m = &r.app.pages[&1].as_ref().unwrap().marks[0];
        assert_eq!(m.kind, document::Kind::Ink);
        for (u, v) in bounds.into_iter().zip(m.bounds) {
            assert!((u - v).abs() < 0.0001);
        }
        r.press(Key::Num0, Modifiers::CTRL);
        r.press(Key::R, Modifiers::CTRL | Modifiers::SHIFT);
        let upright = r.app.pages[&1].as_ref().unwrap().marks[0].bounds;
        assert!(
            (upright[0] - bounds[1]).abs() < 0.0001
                && (upright[1] - (1. - bounds[2])).abs() < 0.0001
        );
        assert_eq!(r.app.page, 1);
        return;
    }
    r.settle();
    assert_eq!(r.app.count, 4);
    r.press(Key::K, Modifiers::CTRL);
    assert!(r.app.palette.is_some());
    r.step(vec![Event::Text("9".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.palette.is_some() && r.app.page == 0);
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::K, Modifiers::CTRL);
    r.step(vec![Event::Text("3".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.palette.is_none());
    assert_eq!(r.app.page, 2);
    r.press(Key::K, Modifiers::CTRL);
    r.step(vec![Event::Text("rotate".into())]);
    r.press(Key::ArrowDown, Modifiers::NONE);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m12-commands");
    r.press(Key::Enter, Modifiers::NONE);
    assert_eq!(r.app.rotation, 3);
    r.press(Key::R, Modifiers::CTRL);
    r.press(Key::K, Modifiers::CTRL);
    r.press(Key::Escape, Modifiers::NONE);
    assert!(r.app.palette.is_none());
    r.press(Key::Home, Modifiers::NONE);
    r.press(Key::D, Modifiers::CTRL);
    assert!(r.app.dialog == Some(Action::Properties));
    assert!(
        !r.app
            .properties
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .fonts
            .is_empty()
    );
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m08-properties");
    r.press(Key::Escape, Modifiers::NONE);
    assert!(r.app.dialog.is_none());
    r.press(Key::Num1, Modifiers::CTRL);
    r.press(Key::Num3, Modifiers::CTRL);
    assert_eq!(r.app.pages.len(), 2);
    r.press(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(r.app.page, 2);
    r.press(Key::Num4, Modifiers::CTRL);
    assert!(r.app.pages.contains_key(&1) && r.app.pages.contains_key(&2));
    r.capture("m11-facing");
    r.press(Key::ArrowRight, Modifiers::NONE);
    assert_eq!((r.app.page, r.app.pages.len()), (3, 1));
    r.press(Key::Home, Modifiers::NONE);
    assert_eq!(r.app.pages.len(), 1);
    r.press(Key::Num1, Modifiers::CTRL);
    r.press(Key::G, Modifiers::CTRL);
    r.step(vec![Event::Text("3".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert_eq!(r.app.page, 2);
    r.press(Key::Home, Modifiers::NONE);
    r.press(Key::Num3, Modifiers::CTRL);
    assert_eq!(r.app.pages.len(), 1);
    let first = r.app.pages[&0].as_ref().unwrap();
    let text = first.letters.iter().map(|l| l.value).collect::<String>();
    let index = text.find("tidal").unwrap();
    let page = r.app.layout.pages[0].rect(
        Rect::from_min_max(pos2(229., 51.), pos2(1008., 700.)),
        0.,
        0.,
        1.,
    );
    let start = find::glyph(&first.letters[index], page).center();
    let end = find::glyph(&first.letters[index + 4], page).center();
    r.step(vec![Event::PointerMoved(start)]);
    r.step(vec![mouse(start, true)]);
    r.step(vec![Event::PointerMoved(end)]);
    r.step(vec![mouse(end, false)]);
    r.step(vec![Event::Copy]);
    assert!(
        r.output
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c,OutputCommand::CopyText(s) if s=="tidal")),
        "selection {:?}",
        r.app.find.selection
    );
    r.capture("selection");
    r.markup_flow();
    r.press(Key::Escape, Modifiers::NONE);
    r.step(vec![
        Event::PointerMoved(pos2(500., 350.)),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Trackpad,
            delta: vec2(0., -430.),
            modifiers: Modifiers::NONE,
        },
    ]);
    for _ in 0..80 {
        r.step(vec![]);
    }
    r.settle();
    assert_eq!(r.app.page, 1);
    assert!(r.app.pages.contains_key(&0) && r.app.pages.contains_key(&1));
    r.capture("continuous");
    let position = r.app.scroll;
    r.press(Key::I, Modifiers::CTRL);
    assert!(r.app.night && r.app.scroll == position);
    r.press(Key::Num1, Modifiers::CTRL);
    assert!(r.app.single_page);
    assert_eq!(r.app.pages.len(), 1);
    assert!(r.app.pages[&1].is_some());
    r.capture("single-night");
    let flick = || {
        vec![
            Event::PointerMoved(pos2(500., 350.)),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                phase: TouchPhase::Move,
                source: MouseWheelSource::Trackpad,
                delta: vec2(0., -60.),
                modifiers: Modifiers::NONE,
            },
        ]
    };
    r.step(flick());
    r.step(flick());
    r.settle();
    assert_eq!(r.app.page, 2);
    r.press(Key::Home, Modifiers::NONE);
    r.press(Key::Num2, Modifiers::CTRL);
    let top = r.app.scroll;
    r.press(Key::ArrowDown, Modifiers::NONE);
    assert!(r.app.scroll > top && r.app.page == 0);
    r.press(Key::Num0, Modifiers::CTRL);
    r.press(Key::PageDown, Modifiers::NONE);
    r.press(Key::I, Modifiers::CTRL);
    r.press(Key::Num1, Modifiers::CTRL);
    assert!(!r.app.night && !r.app.single_page);
    assert_eq!(r.app.page, 1);
    r.app.side.pane = 1;
    r.press(Key::F, Modifiers::CTRL);
    r.step(vec![Event::Text("tide".into())]);
    r.settle();
    assert_eq!(r.app.find.results.len(), 4);
    r.press(Key::N, Modifiers::NONE);
    assert_eq!(r.app.find.index, 0, "Typing in Find must not navigate");
    assert!(r.app.find.results[0].excerpt.contains("tide"));
    r.click(pos2(564., 54.));
    r.settle();
    assert!(r.app.find.list);
    r.click(pos2(308., 54.));
    r.settle();
    assert!(r.app.find.case_sensitive);
    r.click(pos2(308., 54.));
    r.settle();
    assert!(!r.app.find.case_sensitive);
    r.click(pos2(98., 272.));
    r.settle();
    assert_eq!((r.app.find.index, r.app.page), (2, 2));
    r.capture("m07-results");
    r.press(Key::N, Modifiers::NONE);
    assert_eq!(r.app.find.index, 3);
    r.press(Key::N, Modifiers::SHIFT);
    assert_eq!(r.app.find.index, 2);
    r.click(pos2(98., 108.));
    r.settle();
    assert_eq!(r.app.page, 0);
    r.click(pos2(355., 54.));
    r.settle();
    r.press(Key::F3, Modifiers::NONE);
    assert_eq!(r.app.page, 1);
    r.capture("chapters-search");
    r.press(Key::F3, Modifiers::SHIFT);
    assert_eq!(r.app.page, 0);
    r.press(Key::Enter, Modifiers::NONE);
    assert_eq!(r.app.page, 1);
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::R, Modifiers::CTRL);
    assert_eq!(r.app.rotation, 1);
    r.press(Key::Num2, Modifiers::CTRL);
    assert_eq!(r.app.fit, Fit::Width);
    r.press(Key::Equals, Modifiers::CTRL);
    assert!(r.app.zoom > 1.);
    r.press(Key::Num0, Modifiers::CTRL);
    assert_eq!(r.app.fit, Fit::Page);
    r.press(Key::Num1, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(r.app.fit, Fit::Fixed);
    assert_eq!(r.app.layout.pages[1].size, vec2(380., 760.));
    let anchor = pos2(633., 280.);
    let fraction = |r: &TestReader| {
        let view = Rect::from_min_max(pos2(229., 51.), pos2(1008., 700.));
        let rect = r.app.layout.pages[1].rect(view, r.app.scroll, r.app.pan, 1.);
        (anchor - rect.min) / rect.size()
    };
    let prior = fraction(&r);
    let draws = r.app.fallback_draws;
    let start = std::time::Instant::now();
    r.step(vec![Event::PointerMoved(anchor), Event::Zoom(2.5)]);
    assert!(r.app.fallback_draws > draws);
    eprintln!(
        "zoom event to retained frame {:?}, {} retained draws",
        start.elapsed(),
        r.app.fallback_draws - draws
    );
    r.capture("beta-zoom-pending");
    r.settle();
    assert!((fraction(&r) - prior).length() < 0.003);
    let start = std::time::Instant::now();
    let mut covered = 0;
    for i in 0..12 {
        let before = r.app.fallback_draws;
        r.step(vec![Event::Zoom(if i % 2 == 0 { 1.04 } else { 1. / 1.04 })]);
        if r.app.fallback_draws > before {
            covered += 1;
        }
    }
    let elapsed = start.elapsed();
    r.settle();
    eprintln!(
        "Retained frames {covered}/12, input loop {elapsed:?}, settled {:?}",
        start.elapsed()
    );
    assert_eq!(covered, 12);
    r.press(Key::Num0, Modifiers::CTRL);
    r.app.state_root = Some(PathBuf::from(format!(
        "target/state-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    r.press(Key::B, Modifiers::CTRL);
    assert!(r.app.side.bookmarks.contains_key(&1));
    r.press(Key::F2, Modifiers::NONE);
    r.step(vec![Event::Text("Salt marshes".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    r.app.side.bookmarks.clear();
    r.app.restore_bookmarks();
    assert_eq!(r.app.side.bookmarks[&1], "Salt marshes");
    r.app.side.pane = 2;
    r.settle();
    r.capture("m13-bookmarks");
    r.press(Key::F2, Modifiers::NONE);
    r.step(vec![Event::Text("discard".into())]);
    r.press(Key::Escape, Modifiers::NONE);
    assert_eq!(r.app.side.bookmarks[&1], "Salt marshes");
    r.press(Key::B, Modifiers::CTRL);
    r.app.restore_bookmarks();
    assert!(r.app.side.bookmarks.is_empty());
    r.press(Key::B, Modifiers::CTRL);
    r.app.side.pane = 1;
    r.settle();
    assert_eq!(r.app.side.chapters.len(), 4);
    let chapter = pos2(62., 135.);
    r.step(vec![Event::PointerMoved(chapter)]);
    r.step(vec![mouse(chapter, true)]);
    r.step(vec![mouse(chapter, false)]);
    r.settle();
    assert_eq!(r.app.page, 2);
    assert_eq!(r.app.side.bookmarks.len(), 1);
    r.app.remember_open();
    r.app.remember_close().unwrap();
    assert_eq!(r.app.recent.len(), 1);
    r.app.path = Some("fixtures/NoText.pdf".into());
    r.app.remember_open();
    assert_eq!(r.app.recent.len(), 2);
    r.app.path = None;
    r.app.count = 0;
    r.app.page = 0;
    r.app.rotation = 0;
    r.app.side = Default::default();
    r.app.pages.clear();
    r.app.find = Default::default();
    r.settle();
    assert_eq!(r.app.previews.len(), 2);
    assert!(r.app.previews.values().all(Option::is_some));
    r.capture("m16-previews");
    r.app.settings.previews = false;
    r.settle();
    r.capture("m14-recent");
    r.app.settings.previews = true;
    r.settle();
    let remove = r
        .app
        .recent
        .iter()
        .position(|p| p.ends_with("NoText.pdf"))
        .unwrap();
    r.click(pos2(297. + 193. * remove as f32, 203.));
    assert_eq!(r.app.previews.len(), 1);
    assert_eq!(r.app.recent.len(), 1);
    assert!(r.app.recent[0].ends_with("Coastal Notes.pdf"));
    r.press(Key::T, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!((r.app.page, r.app.rotation), (2, 1));
    assert!(r.app.side.bookmarks.contains_key(&1));
    r.app.forget(0);
    assert!(r.app.reopen().is_none());
    r.app.restore_bookmarks();
    assert!(r.app.side.bookmarks.contains_key(&1));
    // Keep a single PDFium worker in this test process.
    r.press(Key::G, Modifiers::NONE);
    r.press(Key::G, Modifiers::NONE);
    assert_eq!(r.app.page, 0);
    r.press(Key::N, Modifiers::NONE);
    assert_eq!(r.app.page, 1);
    r.press(Key::P, Modifiers::NONE);
    assert_eq!(r.app.page, 0);
    r.press(Key::G, Modifiers::SHIFT);
    assert_eq!(r.app.page, r.app.count - 1);
    r.press(Key::Comma, Modifiers::CTRL);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m15-settings");
    r.app.draft.as_mut().unwrap().vim = false;
    r.press(Key::Escape, Modifiers::NONE);
    assert!(r.app.settings.vim && r.app.draft.is_none());
    r.press(Key::Comma, Modifiers::CTRL);
    for _ in 0..15 {
        r.step(vec![]);
    }
    for key in ["Light", "vim", "previews", "restore", "save"] {
        let pt = r
            .ctx
            .data_mut(|d| d.get_temp::<Pos2>(Id::unique(("preferences", key))))
            .unwrap();
        r.click(pt);
    }
    r.settle();
    assert!(!r.app.settings.vim && r.app.draft.is_none());
    assert_eq!(r.ctx.theme(), Theme::Light);
    r.app.dialog = Some(Action::About);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("beta-about");
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::Comma, Modifiers::CTRL);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("beta-preferences-light");
    let narrow = Rect::from_min_size(Pos2::ZERO, vec2(520., 360.));
    for _ in 0..8 {
        let frame = r.ctx.run_ui(
            RawInput {
                screen_rect: Some(narrow),
                ..Default::default()
            },
            |ui| r.app.ui(ui, &mut r.frame),
        );
        r.output.append(frame);
    }
    let save = r
        .ctx
        .data_mut(|d| d.get_temp::<Pos2>(Id::unique(("preferences", "save"))))
        .unwrap();
    assert!(narrow.contains(save), "{save:?}");
    r.press(Key::Escape, Modifiers::NONE);
    r.app.settings = Default::default();
    r.app.load_settings(&r.ctx);
    assert!(!r.app.settings.vim && !r.app.settings.previews && !r.app.settings.restore);
    r.press(Key::P, Modifiers::NONE);
    assert_eq!(r.app.page, r.app.count - 1);
    r.capture("m15-light");
    r.press(Key::K, Modifiers::CTRL);
    r.step(vec![Event::Text("annotation styles".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.dialog == Some(Action::Styles));
    for _ in 0..20 {
        r.step(vec![]);
    }
    r.click(pos2(635., 345.));
    r.click(pos2(401., 438.));
    r.click(pos2(410., 462.));
    r.capture("m19-styles");
    r.click(pos2(373., 495.));
    assert!(r.app.dialog.is_none());
    let pen = r.app.settings.paint(document::Kind::Ink);
    assert_eq!(pen.rgb, [226, 34, 34]);
    assert!(pen.opacity < 100 && pen.width > 2.);
    r.app.settings = Default::default();
    r.app.load_settings(&r.ctx);
    assert_eq!(pen, r.app.settings.paint(document::Kind::Ink));
    r.app.path = Some("../tests/corpus/book-1000.pdf".into());
    r.app.count = 0;
    r.app.pages.clear();
    r.app.layout = Default::default();
    r.app.side = Default::default();
    r.app.find = Default::default();
    r.app.rotation = 0;
    r.settle();
    r.press(Key::End, Modifiers::NONE);
    assert_eq!(r.app.page, 999);
    assert!(r.app.pages.len() <= 2);
    r.press(Key::G, Modifiers::CTRL);
    r.step(vec![Event::Text("941".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert_eq!(r.app.page, 940);
    r.press(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(r.app.page, 999);
    r.press(Key::ArrowRight, Modifiers::ALT);
    assert_eq!(r.app.page, 940);
    r.press(Key::PageDown, Modifiers::SHIFT);
    assert_eq!(r.app.page, 950);
    r.press(Key::ArrowLeft, Modifiers::ALT);
    r.press(Key::PageUp, Modifiers::CTRL);
    assert_eq!(r.app.page, 939);
    assert!(r.app.history.forward.is_empty());
    r.press(Key::A, Modifiers::CTRL);
    assert_eq!(r.app.find.selection.unwrap().0, 939);
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::Space, Modifiers::NONE);
    assert_eq!(r.app.page, 940);
    r.capture("page-941");
    r.app.path = Some("fixtures/NoText.pdf".into());
    r.app.count = 0;
    r.app.page = 0;
    r.app.pages.clear();
    r.app.layout = Default::default();
    r.app.side = Default::default();
    r.app.find = Default::default();
    r.settle();
    r.press(Key::F, Modifiers::CTRL);
    r.step(vec![Event::Text("sample".into())]);
    r.settle();
    assert_eq!(r.app.find.next, 1);
    assert!(!r.app.find.has_text && !r.app.find.skipped && r.app.find.results.is_empty());
    r.app.path = Some("../tests/corpus/linked.pdf".into());
    r.app.count = 0;
    r.app.pages.clear();
    r.app.layout = Default::default();
    r.app.side = Default::default();
    r.app.find = Default::default();
    r.settle();
    for rotation in 0..4 {
        let link_point = |r: &TestReader, idx: usize| {
            let page = r.app.layout.pages[0].rect(
                Rect::from_min_max(pos2(229., 51.), pos2(1008., 700.)),
                r.app.scroll,
                r.app.pan,
                1.,
            );
            let [x, y, a, b] = r.app.pages[&0].as_ref().unwrap().links[idx].bounds;
            page.min + vec2(x + a, y + b) * 0.5 * page.size()
        };
        assert_eq!(r.app.rotation, rotation);
        r.click(link_point(&r, 0));
        assert_eq!(r.app.page, 2);
        r.press(Key::ArrowLeft, Modifiers::ALT);
        assert_eq!(r.app.page, 0);
        r.click(link_point(&r, 1));
        assert_eq!(r.app.editor.web.as_deref(), Some("https://example.com/"));
        r.press(Key::Escape, Modifiers::NONE);
        assert!(r.app.editor.web.is_none());
        r.press(Key::R, Modifiers::CTRL);
    }
    r.app.path = Some("../tests/corpus/form.pdf".into());
    r.app.count = 0;
    r.app.pages.clear();
    r.app.layout = Default::default();
    r.app.side = Default::default();
    r.app.find = Default::default();
    r.app.editor = Default::default();
    r.settle();
    let field = |r: &TestReader, i: usize| r.app.pages[&0].as_ref().unwrap().fields[i].clone();
    let point = |r: &TestReader, i| {
        let page = r.app.layout.pages[0].rect(
            Rect::from_min_max(pos2(229., 51.), pos2(1008., 700.)),
            r.app.scroll,
            r.app.pan,
            1.,
        );
        let [x, y, a, b] = field(r, i).bounds;
        page.min + vec2(x + a, y + b) * 0.5 * page.size()
    };
    r.click(point(&r, 0));
    assert!(r.app.editor.blocked());
    r.step(vec![Event::Text("Ada Lovelace".into())]);
    r.settle();
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m25-format");
    r.click(pos2(576., 139.));
    r.press(Key::Enter, Modifiers::CTRL);
    assert_eq!(field(&r, 0).value, "Ada Lovelace");
    assert_eq!(field(&r, 0).style().unwrap().0, 0);
    r.press(Key::Z, Modifiers::CTRL);
    assert_eq!(field(&r, 0).style().unwrap().0, 12);
    r.press(Key::Y, Modifiers::CTRL);
    assert_eq!(field(&r, 0).style().unwrap().0, 0);
    r.click(point(&r, 1));
    assert!(r.app.editor.blocked());
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::R, Modifiers::CTRL);
    r.click(point(&r, 2));
    assert!(field(&r, 2).checked);
    r.press(Key::Z, Modifiers::CTRL);
    assert!(!field(&r, 2).checked);
    r.press(Key::Y, Modifiers::CTRL);
    assert!(field(&r, 2).checked);
    r.press(Key::R, Modifiers::CTRL | Modifiers::SHIFT);
    r.capture("m25-filled");
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, Some((0, 0)));
    r.press(Key::F6, Modifiers::SHIFT);
    assert_eq!(r.app.editor.field_focus, Some((0, 2)));
    assert!(field(&r, 2).checked);
    r.press(Key::Enter, Modifiers::NONE);
    assert!(!field(&r, 2).checked);
    r.press(Key::Z, Modifiers::CTRL);
    assert!(field(&r, 2).checked);
    r.app.path = Some("fixtures/SharedFields.pdf".into());
    r.app.count = 0;
    r.app.pages.clear();
    r.app.layout = Default::default();
    r.app.side = Default::default();
    r.app.find = Default::default();
    r.app.editor = Default::default();
    r.settle();
    r.click(point(&r, 1));
    r.step(vec![Event::Text("Saffron".into())]);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m28-inline");
    r.press(Key::Enter, Modifiers::NONE);
    assert_eq!(field(&r, 1).value, "Saffron");
    r.click(point(&r, 2));
    assert!(r.app.editor.blocked());
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m26-list");
    r.press(Key::ArrowDown, Modifiers::NONE);
    r.press(Key::Escape, Modifiers::NONE);
    assert_eq!(field(&r, 2).choice, Some(0));
    r.press(Key::F6, Modifiers::SHIFT);
    assert_eq!(r.app.editor.field_focus, Some((0, 2)));
    r.capture("m27-focus");
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.editor.blocked());
    r.press(Key::ArrowDown, Modifiers::NONE);
    r.press(Key::Enter, Modifiers::CTRL);
    assert_eq!(field(&r, 2).value, "LHR");
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.page, 1);
    assert_eq!(r.app.editor.field_focus, Some((1, 0)));
    r.capture("m29-next");
    r.press(Key::F6, Modifiers::SHIFT);
    assert_eq!(r.app.editor.field_focus, Some((0, 2)));
    r.press(Key::F6, Modifiers::NONE);
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, Some((1, 1)));
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.editor.blocked());
    r.press(Key::Escape, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, None);
    r.press(Key::F6, Modifiers::SHIFT);
    assert_eq!(r.app.editor.field_focus, Some((1, 1)));
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, Some((0, 0)));
    assert!(field(&r, 0).checked);
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, Some((0, 1)));
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.editor.blocked());
    r.press(Key::Escape, Modifiers::NONE);
    r.press(Key::R, Modifiers::CTRL);
    r.click(point(&r, 1));
    assert!(r.app.editor.blocked());
    r.step(vec![Event::Text("cancelled".into())]);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m28-rotated");
    r.press(Key::Escape, Modifiers::NONE);
    assert_eq!(field(&r, 1).value, "Saffron");

    r.press(Key::R, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(r.app.rotation, 0);
    let source = PathBuf::from("fixtures/Multiline.pdf");
    let bytes = std::fs::read(&source).unwrap();
    let open = |r: &mut TestReader, path| {
        r.app.path = Some(path);
        r.app.count = 0;
        r.app.pages.clear();
        r.app.layout = Default::default();
        r.app.side = Default::default();
        r.app.editor = Default::default();
        r.settle();
    };
    open(&mut r, source.clone());
    assert!(field(&r, 0).multiline);
    r.press(Key::F6, Modifiers::NONE);
    r.press(Key::F6, Modifiers::NONE);
    assert_eq!(r.app.editor.field_focus, Some((10, 0)));
    r.press(Key::F6, Modifiers::SHIFT);
    assert_eq!(r.app.editor.field_focus, Some((0, 0)));
    r.press(Key::Enter, Modifiers::NONE);
    r.step(vec![Event::Text("First line".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    assert!(r.app.editor.blocked());
    r.step(vec![Event::Text("Second line".into())]);
    r.settle();
    r.capture("m30-inline");
    r.press(Key::Enter, Modifiers::CTRL);
    let value = |r: &TestReader| field(r, 0).value.replace("\r\n", "\n").replace('\r', "\n");
    assert_eq!(value(&r), "First line\nSecond line");
    r.press(Key::Z, Modifiers::CTRL);
    assert!(value(&r).is_empty());
    r.press(Key::Y, Modifiers::CTRL);
    r.click(point(&r, 0));
    r.step(vec![Event::Text("More notes\n".repeat(25))]);
    for _ in 0..15 {
        r.step(vec![]);
    }
    r.capture("m30-overflow");
    r.press(Key::Escape, Modifiers::NONE);
    assert_eq!(value(&r), "First line\nSecond line");
    let copy = PathBuf::from(format!(
        "target/m30-{}.pdf",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    r.app.editor.queue_save(copy.clone());
    r.settle();
    assert!(!r.app.editor.dirty());
    assert_eq!(std::fs::read(source).unwrap(), bytes);
    open(&mut r, copy);
    assert_eq!(value(&r), "First line\nSecond line");
    r.capture("m30-reopened");
    let pick = |r: &mut TestReader, n: i32, modifiers| {
        let pos = pos2(100., 145. + n as f32 * 151.);
        r.step(vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(pos),
        ]);
        for pressed in [true, false] {
            r.step(vec![Event::PointerButton {
                pos,
                pressed,
                modifiers,
                button: PointerButton::Primary,
            }]);
        }
        r.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        r.settle();
    };
    pick(&mut r, 2, Modifiers::CTRL);
    assert_eq!(r.app.side.selected, [0, 2].into());
    pick(&mut r, 3, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(r.app.side.selected, [0, 2, 3].into());
    assert_eq!(r.app.page, 0);
    r.press(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(r.app.page, 1);
    assert_eq!(r.app.side.selected, [0, 2, 3].into());
    r.capture("m31-pages");
    pick(&mut r, 1, Modifiers::SHIFT);
    assert_eq!(r.app.side.selected, [1, 2].into());
    pick(&mut r, 1, Modifiers::CTRL);
    assert_eq!(r.app.side.selected, [2].into());
    r.click(pos2(185., 56.));
    assert!(r.app.side.selected.is_empty());
    assert_eq!(r.app.page, 1);
    pick(&mut r, 3, Modifiers::SHIFT);
    assert_eq!(r.app.side.selected, [1, 2, 3].into());
    pick(&mut r, 0, Modifiers::NONE);
    assert_eq!(r.app.page, 0);
    assert!(r.app.side.selected.is_empty());
    let original = PathBuf::from("fixtures/Coastal Notes.pdf");
    let bytes = std::fs::read(&original).unwrap();
    r.app.state_root = None;
    open(&mut r, original.clone());
    let sizes = r.app.sizes.clone();
    r.app.set_bookmark(0, Some("Start".into()));
    pick(&mut r, 2, Modifiers::CTRL);
    let from = pos2(100., 145.);
    let to = pos2(100., 640.);
    r.step(vec![Event::PointerMoved(from), mouse(from, true)]);
    r.step(vec![Event::PointerMoved(to)]);
    r.capture("m33-drop");
    let thumb = r.app.side.thumbs[&0].as_ref().unwrap().id();
    let draws = r.app.fallback_draws;
    r.step(vec![mouse(to, false)]);
    r.settle();
    assert!(r.app.fallback_draws > draws);
    let moved = vec![sizes[1], sizes[3], sizes[0], sizes[2]];
    assert_eq!(r.app.sizes, moved);
    assert_eq!(r.app.side.bookmarks[&2], "Start");
    assert_eq!(r.app.editor.source_page(2), 0);
    assert_eq!(r.app.side.thumbs[&2].as_ref().unwrap().id(), thumb);
    assert_eq!(r.app.side.chapters[0].page, Some(2));
    assert_eq!(r.app.side.selected, [2, 3].into());
    r.capture("m33-moved");
    r.press(Key::Z, Modifiers::CTRL);
    assert_eq!(r.app.sizes, sizes);
    assert_eq!(r.app.side.bookmarks[&0], "Start");
    assert!(!r.app.editor.dirty());
    r.press(Key::Y, Modifiers::CTRL);
    assert_eq!(r.app.sizes, moved);
    let path = PathBuf::from(format!(
        "target/m33-{}.pdf",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    r.app.editor.queue_save(path.clone());
    r.settle();
    assert!(!r.app.editor.dirty());
    assert_eq!(std::fs::read(original).unwrap(), bytes);
    open(&mut r, path);
    assert_eq!(r.app.sizes, moved);
    assert_eq!(r.app.side.chapters[0].page, Some(2));
    r.app.set_bookmark(2, Some("Start".into()));
    pick(&mut r, 0, Modifiers::NONE);
    r.press(Key::K, Modifiers::CTRL);
    r.step(vec![Event::Text("insert blank".into())]);
    r.press(Key::Enter, Modifiers::NONE);
    r.settle();
    let mut inserted = moved.clone();
    inserted.insert(1, moved[0]);
    assert_eq!(r.app.sizes, inserted);
    assert_eq!(r.app.page, 1);
    assert!(r.app.pages[&1].as_ref().unwrap().letters.is_empty());
    assert_eq!(r.app.side.chapters[0].page, Some(3));
    assert_eq!(r.app.side.bookmarks[&3], "Start");
    r.app.set_bookmark(1, Some("Blank".into()));
    r.capture("m34-blank");
    r.press(Key::Z, Modifiers::CTRL);
    assert_eq!(r.app.sizes, moved);
    assert_eq!(r.app.side.bookmarks.len(), 1);
    assert_eq!(r.app.side.bookmarks[&2], "Start");
    r.press(Key::Y, Modifiers::CTRL);
    assert_eq!(r.app.side.bookmarks[&1], "Blank");
    let copy = r.app.path.as_ref().unwrap().with_extension("blank.pdf");
    r.app.editor.queue_save(copy.clone());
    r.settle();
    assert!(!r.app.editor.dirty());
    open(&mut r, copy);
    assert_eq!(r.app.sizes, inserted);
    assert_eq!(r.app.side.chapters[0].page, Some(3));
    assert_eq!(std::fs::read("fixtures/Coastal Notes.pdf").unwrap(), bytes);
}

impl TestReader {
    fn click(&mut self, pt: Pos2) {
        self.step(vec![Event::PointerMoved(pt)]);
        self.step(vec![mouse(pt, true)]);
        self.step(vec![mouse(pt, false)]);
        self.settle();
    }
    fn drag_mark(&mut self, a: Pos2, b: Pos2) {
        self.step(vec![Event::PointerMoved(a)]);
        self.step(vec![mouse(a, true)]);
        self.step(vec![Event::PointerMoved(b)]);
        self.step(vec![mouse(b, false)]);
        self.settle();
    }
    fn markup_flow(&mut self) {
        use document::Kind;
        let original = self.app.path.clone().unwrap();
        let bytes = std::fs::read(&original).unwrap();
        self.press(Key::H, Modifiers::CTRL);
        assert_eq!(
            self.app.pages[&0].as_ref().unwrap().marks[0].kind,
            Kind::Highlight
        );
        self.press(Key::E, Modifiers::CTRL);
        let at = pos2(430., 325.);
        self.step(vec![Event::PointerMoved(at)]);
        self.step(vec![mouse(at, true)]);
        for pt in [
            pos2(455., 340.),
            pos2(503., 310.),
            pos2(550., 329.),
            pos2(610., 304.),
        ] {
            self.step(vec![Event::PointerMoved(pt)]);
        }
        self.step(vec![mouse(pos2(610., 304.), false)]);
        self.settle();
        assert_eq!(
            self.app.pages[&0].as_ref().unwrap().marks[1].kind,
            Kind::Ink
        );
        self.press(Key::Num6, Modifiers::CTRL);
        let note = pos2(790., 208.);
        self.click(note);
        assert!(self.app.editor.blocked());
        self.step(vec![Event::Text("Check the tide table".into())]);
        self.press(Key::Enter, Modifiers::CTRL);
        let marks = &self.app.pages[&0].as_ref().unwrap().marks;
        assert_eq!(marks[2].contents, "Check the tide table");
        assert!(self.app.editor.dirty());
        self.press(Key::Escape, Modifiers::NONE);
        self.capture("m02-annotations");
        self.click(pos2(141., 17.));
        for _ in 0..18 {
            self.step(vec![]);
        }
        self.capture("m02-tools");
        self.click(pos2(175., 216.));
        assert_eq!(self.app.editor.tool, editor::Tool::Inspect);
        self.click(note);
        assert!(self.app.editor.deletable());
        for _ in 0..20 {
            self.step(vec![]);
        }
        self.capture("m02-note");
        self.click(pos2(65., 160.));
        assert!(self.app.editor.blocked());
        self.press(Key::Escape, Modifiers::NONE);
        assert!(!self.app.editor.blocked());
        self.click(pos2(65., 160.));
        assert!(self.app.editor.blocked());
        self.press(Key::A, Modifiers::COMMAND);
        self.step(vec![Event::Text("Updated tide table".into())]);
        self.capture("m18-edit-note");
        self.press(Key::Enter, Modifiers::CTRL);
        let contents = |r: &Self| r.app.pages[&0].as_ref().unwrap().marks[2].contents.clone();
        assert_eq!(contents(self), "Updated tide table");
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(contents(self), "Check the tide table");
        self.press(Key::Y, Modifiers::CTRL);
        assert_eq!(contents(self), "Updated tide table");
        self.click(note);
        self.press(Key::Delete, Modifiers::NONE);
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 2);
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 3);
        self.press(Key::Y, Modifiers::CTRL);
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 2);
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::K, Modifiers::CTRL);
        self.step(vec![Event::Text("eraser".into())]);
        self.press(Key::Enter, Modifiers::NONE);
        assert_eq!(self.app.editor.tool, editor::Tool::Erase);
        self.click(pos2(670., 410.));
        assert_eq!(contents(self), "Updated tide table");
        self.step(vec![Event::PointerMoved(note)]);
        self.settle();
        self.capture("m20-eraser");
        self.click(note);
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 2);
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(contents(self), "Updated tide table");
        self.press(Key::Y, Modifiers::CTRL);
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 2);
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::Escape, Modifiers::NONE);
        assert_eq!(self.app.editor.tool, editor::Tool::Read);
        self.press(Key::Num7, Modifiers::CTRL);
        let point = pos2(511., 395.);
        self.click(point);
        assert!(self.app.editor.blocked());
        self.step(vec![Event::Text("High tide at noon".into())]);
        self.settle();
        for _ in 0..20 {
            self.step(vec![]);
        }
        self.capture("m21-editor");
        self.press(Key::Enter, Modifiers::CTRL);
        let text = |r: &Self| r.app.pages[&0].as_ref().unwrap().marks[3].clone();
        assert_eq!(text(self).contents, "High tide at noon");
        self.app.editor.tool = editor::Tool::Inspect;
        self.click(point + vec2(5., 4.));
        self.settle();
        for _ in 0..20 {
            self.step(vec![]);
        }
        self.capture("m21-text");
        let initial = text(self);
        let start = point + vec2(8., 4.);
        self.drag_mark(start, start + vec2(50., 30.));
        let moved = text(self);
        assert!(moved.anchor[0] > initial.anchor[0] && moved.anchor[1] > initial.anchor[1]);
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(initial, text(self));
        self.click(start);
        let page = self.app.layout.pages[0].size;
        let handle = point
            + vec2(
                page.x * (initial.bounds[2] - initial.bounds[0]) + 8.,
                page.y * (initial.bounds[3] - initial.bounds[1]) * 0.5,
            );
        self.drag_mark(handle, point + vec2(50., 5.));
        let wrapped = text(self);
        assert!(wrapped.style.unwrap().width > 0 && wrapped.bounds[3] > initial.bounds[3]);
        self.capture("m21-wrapped");
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(initial, text(self));
        self.click(start);
        self.settle();
        assert!(self.app.editor.deletable());
        self.click(pos2(65., 185.));
        assert!(self.app.editor.blocked());
        self.press(Key::A, Modifiers::COMMAND);
        self.step(vec![Event::Text("Low tide".into())]);
        self.press(Key::Enter, Modifiers::CTRL);
        assert_eq!(text(self).contents, "Low tide");
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(text(self).contents, "High tide at noon");
        self.press(Key::Y, Modifiers::CTRL);
        assert_eq!(text(self).contents, "Low tide");
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::Escape, Modifiers::NONE);
        let png = PathBuf::from(format!("target/picture-{}.png", std::process::id()));
        image::RgbaImage::from_fn(160, 80, |x, y| {
            let x = x as f32;
            let y = y as f32;
            if (x - 110.).hypot(y - 25.) < 13. {
                image::Rgba([255, 176, 35, 255])
            } else if y > 48. + 8. * (x / 18.).sin() {
                image::Rgba([15, 134, 144, 255])
            } else {
                image::Rgba([18, 78, 122, 64])
            }
        })
        .save(&png)
        .unwrap();
        self.app.editor.arm_picture(&png);
        self.click(point);
        let picture = text(self);
        assert_eq!(picture.kind, Kind::Picture);
        self.click(start);
        for _ in 0..20 {
            self.step(vec![]);
        }
        self.capture("m22-picture");
        let handle = point
            + vec2(
                page.x * (picture.bounds[2] - picture.bounds[0]) + 8.,
                page.y * (picture.bounds[3] - picture.bounds[1]) * 0.5,
            );
        self.drag_mark(handle, handle - vec2(60., 0.));
        let small = text(self);
        let size =
            |m: &document::Mark| page * vec2(m.bounds[2] - m.bounds[0], m.bounds[3] - m.bounds[1]);
        assert!(
            size(&small).x < size(&picture).x
                && (size(&small).x / size(&small).y - 2.).abs() < 0.01
        );
        self.click(start);
        let draws = self.app.fallback_draws;
        self.drag_mark(start, start + vec2(65., 85.));
        assert!(self.app.fallback_draws > draws);
        assert!(text(self).anchor[0] > small.anchor[0]);
        self.capture("m22-moved");
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(text(self), small);
        self.press(Key::Z, Modifiers::CTRL);
        assert_eq!(text(self), picture);
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::Escape, Modifiers::NONE);
        let root = PathBuf::from(format!(
            "target/sign-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = self.app.state_root.replace(root.clone());
        self.press(Key::K, Modifiers::CTRL);
        self.step(vec![Event::Text("signature".into())]);
        self.press(Key::Enter, Modifiers::NONE);
        assert!(self.app.editor.blocked());
        for _ in 0..20 {
            self.step(vec![]);
        }
        let a = pos2(370., 415.);
        self.step(vec![Event::PointerMoved(a), mouse(a, true)]);
        for i in 0..110 {
            self.step(vec![Event::PointerMoved(pos2(
                a.x + i as f32 * 2.5,
                a.y - (i as f32 / 7.).sin() * 25.,
            ))]);
        }
        self.step(vec![mouse(pos2(645., 415.), false)]);
        self.capture("m23-pad");
        assert!(!root.join("signatures").exists());
        self.click(pos2(327., 474.));
        self.click(pos2(364., 498.));
        assert_eq!(self.app.editor.tool, editor::Tool::Draw(Kind::Picture));
        assert_eq!(
            std::fs::read_dir(root.join("signatures")).unwrap().count(),
            1
        );
        self.click(point);
        assert_eq!(text(self).kind, Kind::Picture);
        self.capture("m23-placed");
        self.press(Key::Z, Modifiers::CTRL);
        self.press(Key::K, Modifiers::CTRL);
        self.step(vec![Event::Text("signature".into())]);
        self.press(Key::Enter, Modifiers::NONE);
        for _ in 0..20 {
            self.step(vec![]);
        }
        self.click(pos2(500., 306.));
        self.settle();
        self.capture("m23-saved");
        self.press(Key::Escape, Modifiers::NONE);
        self.press(Key::Escape, Modifiers::NONE);
        self.app.state_root = old;
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        if cfg!(test) {
            command.args(["--exact", "checks::reading_flow", "--nocapture"]);
        } else {
            command.arg("--check-reader");
        }
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        let root = PathBuf::from(format!("target/session-{id}"));
        let (window, first) = session::Session::join(&root).unwrap();
        assert!(first);
        let files = vec![
            PathBuf::from("fixtures/Coastal Notes.pdf"),
            PathBuf::from("fixtures/NoText.pdf"),
        ];
        window.register(&recent::entry(&root, &files[0])).unwrap();
        let child = command.env("RUNE_TEST_SECOND_WINDOW", id).output().unwrap();
        assert!(
            child.status.success()
                && (!cfg!(test) || String::from_utf8_lossy(&child.stdout).contains("1 passed")),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        drop(window);
        let old_root = self.app.state_root.replace(root);
        self.app.recent = files.clone();
        assert_eq!(self.app.start_session(vec![]), files);
        self.app.session = None;
        assert!(
            self.app
                .start_session(vec!["--new-window".into()])
                .is_empty()
        );
        self.app.session = None;
        self.app.recent.pop();
        assert_eq!(self.app.start_session(vec![]), files[..1]);
        self.app.session = None;
        self.app.settings.restore = false;
        assert!(self.app.start_session(vec![]).is_empty());
        self.app.session = None;
        self.app.settings.restore = true;
        assert_eq!(self.app.start_session(vec![files[1].clone()]), files[1..]);
        self.app.session = None;
        self.app.recent.clear();
        self.app.state_root = old_root;
        assert_eq!(
            (self.app.page, self.app.rotation, self.app.zoom),
            (0, 0, 1.)
        );
        assert!(self.app.editor.dirty());
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 3);
        self.press(Key::W, Modifiers::CTRL);
        assert!(self.app.editor.blocked());
        self.press(Key::Escape, Modifiers::NONE);
        // Drag real text in an active markup tool rather than using a
        // pre-existing selection. Keep the saved sample useful for review.
        for (kind, word) in [
            (Kind::Underline, "low water"),
            (Kind::Strike, "small shells"),
        ] {
            self.app.editor.tool = editor::Tool::Draw(kind);
            let letters = &self.app.pages[&0].as_ref().unwrap().letters;
            let index = letters
                .iter()
                .map(|l| l.value)
                .collect::<String>()
                .find(word)
                .unwrap();
            let page = self.app.layout.pages[0].rect(
                Rect::from_min_max(pos2(229., 51.), pos2(1008., 700.)),
                0.,
                0.,
                1.,
            );
            let start = find::glyph(&letters[index], page).center();
            let end = find::glyph(&letters[index + word.len() - 1], page).center();
            self.step(vec![Event::PointerMoved(start)]);
            self.step(vec![mouse(start, true)]);
            self.step(vec![Event::PointerMoved(end)]);
            self.step(vec![mouse(end, false)]);
            self.settle();
            assert_eq!(
                self.app.pages[&0]
                    .as_ref()
                    .unwrap()
                    .marks
                    .last()
                    .unwrap()
                    .kind,
                kind
            );
        }
        let copy = PathBuf::from(format!(
            "target/m02-copy-{}-{}.pdf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        self.app.editor.queue_save(copy.clone());
        self.settle();
        assert!(!self.app.editor.dirty());
        self.press(Key::Escape, Modifiers::NONE);
        assert_eq!(std::fs::read(&original).unwrap(), bytes);
        self.app.editor = Default::default();
        self.app.path = Some(copy);
        self.app.count = 0;
        self.app.pages.clear();
        self.app.side = Default::default();
        self.settle();
        assert_eq!(self.app.pages[&0].as_ref().unwrap().marks.len(), 5);
        self.capture("m02-reopened");
        self.app.path = Some(original);
        self.app.count = 0;
        self.app.pages.clear();
        self.app.side = Default::default();
        self.settle();
        assert!(self.app.pages[&0].as_ref().unwrap().marks.is_empty());
    }
}
