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
        for _ in 0..500 {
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

#[test]
fn reading_flow() {
    let mut r = TestReader::new("fixtures/Coastal Notes.pdf");
    r.settle();
    assert_eq!(r.app.count, 4);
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
    r.app.side.pane = 1;
    r.press(Key::F, Modifiers::CTRL);
    r.step(vec![Event::Text("tide".into())]);
    r.settle();
    assert_eq!(r.app.find.results.len(), 4);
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
    assert!(r.app.wide);
    r.press(Key::Equals, Modifiers::CTRL);
    assert!(r.app.zoom > 1.);
    r.press(Key::Num0, Modifiers::CTRL);
    assert!(!r.app.wide);
    r.press(Key::B, Modifiers::CTRL);
    assert!(r.app.side.bookmarks.contains(&1));
    assert_eq!(r.app.side.chapters.len(), 4);
    let chapter = pos2(62., 135.);
    r.step(vec![Event::PointerMoved(chapter)]);
    r.step(vec![mouse(chapter, true)]);
    r.step(vec![mouse(chapter, false)]);
    r.settle();
    assert_eq!(r.app.page, 2);
    assert_eq!(r.app.side.bookmarks.len(), 1);
    // Keep a single PDFium worker in this test process.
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
}
