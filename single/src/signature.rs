//! Visual signatures share the editable picture path. Persistence is opt-in.
use super::*;
use image::{Rgba, RgbaImage};
use std::{fs, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::HWND, Graphics::Gdi::*};
const FACES: [&str; 3] = ["Segoe Script", "Segoe Print", "Gabriola"];
type ResultOf<T> = Result<T, &'static str>;

fn crop(im: &RgbaImage) -> ResultOf<RgbaImage> {
    let (mut l, mut t) = im.dimensions();
    let (mut r, mut b) = (0, 0);
    for (x, y, p) in im.enumerate_pixels() {
        if p[3] > 0 {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
        }
    }
    if l >= r || t >= b {
        return Err("Add a visible signature first.");
    }
    Ok(image::imageops::crop_imm(im, l, t, r - l + 1, b - t + 1).to_image())
}

// Draw into a private top-down DIB. No screen or window DC is touched.
fn typed(name: &str, face: &str) -> ResultOf<RgbaImage> {
    let chars: Vec<_> = name.trim().encode_utf16().collect();
    if chars.is_empty() || chars.len() > 128 {
        return Err("Enter a shorter name.");
    }
    let face_w: Vec<_> = face.encode_utf16().chain([0]).collect();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("Cannot prepare font preview.");
        }
        let font = CreateFontW(-96, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 4, 0, face_w.as_ptr());
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 4096;
        info.bmiHeader.biHeight = -256;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut data = null_mut();
        let bitmap = CreateDIBSection(dc, &info, 0, &mut data, null_mut(), 0);
        let result = (|| {
            if font.is_null()
                || bitmap.is_null()
                || data.is_null()
                || SelectObject(dc, font).is_null()
                || SelectObject(dc, bitmap).is_null()
            {
                return Err("Cannot prepare font preview.");
            }
            let mut actual = [0u16; 64];
            GetTextFaceW(dc, 64, actual.as_mut_ptr());
            if !actual.starts_with(&face_w) {
                return Err("Font unavailable. Choose another style.");
            }
            let n = chars.len() as i32;
            let mut glyphs = vec![0u16; chars.len()];
            if GetGlyphIndicesW(dc, chars.as_ptr(), n, glyphs.as_mut_ptr(), 1) == u32::MAX
                || glyphs.contains(&65535)
            {
                return Err("This font cannot display the name.");
            }
            let mut extent = windows_sys::Win32::Foundation::SIZE::default();
            if GetTextExtentPoint32W(dc, chars.as_ptr(), n, &mut extent) == 0 || extent.cx > 3968 {
                return Err("Enter a shorter name.");
            }
            std::ptr::write_bytes(data.cast::<u8>(), 255, 4096 * 256 * 4);
            if TextOutW(dc, 48, 32, chars.as_ptr(), n) == 0 || GdiFlush() == 0 {
                return Err("Cannot draw the name.");
            }
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), 4096 * 256 * 4);
            let im = RgbaImage::from_fn((extent.cx + 128) as u32, 256, |x, y| {
                Rgba([15, 31, 58, 255 - bytes[((4096 * y + x) * 4) as usize]])
            });
            crop(&im)
        })();
        DeleteDC(dc);
        if !font.is_null() {
            DeleteObject(font);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        result
    }
}

fn stroke(im: &mut RgbaImage, a: Pos2, b: Pos2) {
    let count = (a.distance(b) * 2.).ceil().max(1.) as usize;
    for i in 0..=count {
        let p = a + (b - a) * (i as f32 / count as f32);
        for y in (p.y as i32 - 5).max(0)..=(p.y as i32 + 5).min(im.height() as i32 - 1) {
            for x in (p.x as i32 - 5).max(0)..=(p.x as i32 + 5).min(im.width() as i32 - 1) {
                let alpha =
                    ((4.5 - p.distance(pos2(x as f32, y as f32))).clamp(0., 1.) * 255.) as u8;
                let px = im.get_pixel_mut(x as u32, y as u32);
                *px = Rgba([15, 31, 58, px[3].max(alpha)]);
            }
        }
    }
}
fn store(root: &Path, im: &RgbaImage) -> ResultOf<()> {
    let dir = root.join("signatures");
    let error = "Could not save this signature locally.";
    fs::create_dir_all(&dir).map_err(|_| error)?;
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| error)?
        .as_nanos();
    let path = dir.join(format!("sig-{id}.png"));
    let mut file = fs::File::create_new(&path).map_err(|_| error)?;
    if im.write_to(&mut file, image::ImageFormat::Png).is_err() || file.sync_all().is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}
fn saved(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root.join("signatures"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("sig-"))
                .and_then(|s| s.strip_suffix(".png"))
                .is_some_and(|s| s.parse::<u128>().is_ok())
        })
        .collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths
}
pub enum Outcome {
    Wait,
    Cancel,
    Place(document::Picture),
}
#[derive(Default)]
pub struct Pad {
    mode: usize,
    face: usize,
    name: String,
    remember: bool,
    im: Option<RgbaImage>,
    preview: Option<TextureHandle>,
    last: Option<Pos2>,
    segments: Vec<[Pos2; 2]>,
    error: Option<&'static str>,
    files: Vec<PathBuf>,
    index: usize,
    confirm: bool,
}
impl Pad {
    fn load(&mut self, result: ResultOf<RgbaImage>) {
        self.preview = None;
        self.error = result.as_ref().err().copied();
        self.im = result.ok();
        self.confirm = false;
    }
    fn select(&mut self) {
        self.load(
            self.files
                .get(self.index)
                .ok_or("No saved signatures.")
                .and_then(|path| document::Picture::decode(path)),
        );
    }
    pub fn show(&mut self, ctx: &Context, owner: Option<HWND>, root: Option<&Path>) -> Outcome {
        let mut result = Outcome::Wait;
        Modal::new(Id::unique("signature")).show(ctx, |ui| {
            ui.set_width(390.);
            ui.heading("Signature");
            ui.label("Adds a visible mark. No digital certificate is applied.");
            ui.horizontal(|ui| {
                for (mode, label) in ["Draw", "Type", "PNG", "Saved"].into_iter().enumerate() {
                    if ui.selectable_label(self.mode == mode, label).clicked() && self.mode != mode
                    {
                        *self = Self {
                            mode,
                            ..Default::default()
                        };
                        if mode == 3 {
                            self.files = root.map(saved).unwrap_or_default();
                            self.select();
                        }
                    }
                }
            });
            if self.mode == 1 {
                let mut changed = ui
                    .add(
                        TextEdit::singleline(&mut self.name)
                            .hint_text("Your name")
                            .char_limit(64)
                            .desired_width(370.),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    for (i, face) in FACES.iter().enumerate() {
                        changed |= ui.selectable_value(&mut self.face, i, *face).changed();
                    }
                });
                if changed {
                    self.load(typed(&self.name, FACES[self.face]));
                }
            }
            if self.mode == 2 {
                ui.horizontal(|ui| {
                    if ui.button("Choose PNG…").clicked()
                        && let Some(path) = window::choose_picture(owner)
                    {
                        self.load(document::Picture::decode(&path));
                    }
                    if ui
                        .add_enabled(self.im.is_some(), Button::new("Remove white background"))
                        .clicked()
                        && let Some(im) = &mut self.im
                    {
                        for p in im.pixels_mut() {
                            let shade = *p.0[..3].iter().min().unwrap();
                            p[3] = (p[3] as u16 * (255 - shade) as u16 / 255) as u8;
                        }
                        self.preview = None;
                    }
                });
            }
            if self.mode == 3 && !self.files.is_empty() {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.index > 0, Button::new("Previous"))
                        .clicked()
                    {
                        self.index -= 1;
                        self.select();
                    }
                    ui.label(format!("{} / {}", self.index + 1, self.files.len()));
                    if ui
                        .add_enabled(self.index + 1 < self.files.len(), Button::new("Next"))
                        .clicked()
                    {
                        self.index += 1;
                        self.select();
                    }
                    if ui
                        .button(if self.confirm {
                            "Confirm removal"
                        } else {
                            "Remove"
                        })
                        .clicked()
                    {
                        if self.confirm {
                            if fs::remove_file(&self.files[self.index]).is_ok() {
                                self.files.remove(self.index);
                                self.index = 0;
                                self.select();
                            } else {
                                self.error = Some("Could not remove signature.");
                            }
                        } else {
                            self.confirm = true;
                        }
                    }
                });
            }
            let (r, response) = ui.allocate_exact_size(
                vec2(390., 140.),
                if self.mode == 0 {
                    Sense::drag()
                } else {
                    Sense::hover()
                },
            );
            ui.painter().rect_filled(r, 4, Color32::WHITE);
            if self.mode == 0 {
                if response.is_pointer_button_down_on()
                    && let Some(pt) = response.interact_pointer_pos()
                {
                    let q = ((pt - r.min).clamp(Vec2::ZERO, r.size()) * 3.).to_pos2();
                    let im = self.im.get_or_insert_with(|| RgbaImage::new(1170, 420));
                    let prev = self.last.unwrap_or(q);
                    if self.last != Some(q) {
                        stroke(im, prev, q);
                        self.segments.push([prev, q]);
                    }
                    self.last = Some(q);
                    self.preview = None;
                    self.error = None;
                } else {
                    self.last = None;
                }
            }
            if self.mode == 0 && !self.segments.is_empty() {
                let painter = ui.painter_at(r);
                for segment in &self.segments {
                    painter.line_segment(
                        segment.map(|p| r.min + p.to_vec2() / 3.),
                        Stroke::new(2.7, Color32::from_rgb(15, 31, 58)),
                    );
                }
            } else if let Some(im) = &self.im {
                let texture = self.preview.get_or_insert_with(|| {
                    let scale = (1170. / im.width() as f32)
                        .min(420. / im.height() as f32)
                        .min(1.);
                    let thumb = image::imageops::thumbnail(
                        im,
                        ((im.width() as f32 * scale) as u32).max(1),
                        ((im.height() as f32 * scale) as u32).max(1),
                    );
                    ctx.load_texture(
                        "signature",
                        ColorImage::from_rgba_unmultiplied(
                            [thumb.width() as usize, thumb.height() as usize],
                            thumb.as_raw(),
                        ),
                        TextureOptions::LINEAR,
                    )
                });
                let size = texture.resolution_vec2();
                let scale = (r.width() / size.x).min(r.height() / size.y);
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(r.center(), size * scale),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else if self.mode == 0 {
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Draw here",
                    FontId::proportional(16.),
                    Color32::GRAY,
                );
            }
            if self.mode != 3 && root.is_some() {
                ui.checkbox(&mut self.remember, "Save a reusable PNG on this device");
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.im.is_some(), Button::new("Place on page"))
                    .clicked()
                {
                    let prepare = || {
                        let im = crop(self.im.as_ref().ok_or("Missing signature.")?)?;
                        if self.remember
                            && let Some(root) = root
                        {
                            store(root, &im)?;
                        }
                        document::Picture::from_rgba(im)
                    };
                    match prepare() {
                        Ok(pic) => result = Outcome::Place(pic),
                        Err(e) => self.error = Some(e),
                    }
                }
                if self.mode != 3 && ui.button("Clear").clicked() {
                    *self = Self {
                        mode: self.mode,
                        ..Default::default()
                    };
                }
                if ui.button("Cancel").clicked()
                    || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                {
                    result = Outcome::Cancel;
                }
            });
        });
        result
    }
}

#[test]
fn signature_sources() {
    let dir = PathBuf::from(format!(
        "target/signatures-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut im = RgbaImage::new(200, 100);
    assert!(crop(&im).is_err());
    stroke(&mut im, pos2(10., 10.), pos2(170., 60.));
    let drawn = crop(&im).unwrap();
    assert!(drawn.width() < im.width());
    store(&dir, &drawn).unwrap();
    let files = saved(&dir);
    assert_eq!(files.len(), 1);
    assert_eq!(document::Picture::decode(&files[0]).unwrap(), drawn);
    assert!(typed("ABC", "Unavailable Rune Test Font").is_err());
    let sample = typed("Test Name", "Segoe UI").unwrap();
    assert!(sample.width() > sample.height());
    for face in FACES {
        if let Ok(sample) = typed("Test Name", face) {
            assert!(sample.width() > sample.height());
        }
    }
}
