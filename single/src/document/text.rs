//! Editable stamp appearances built from standard PDF fonts.
use super::{
    annotations::{Owned, required},
    *,
};
type ResultOf<T> = Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxStyle {
    pub family: u8,
    pub size: u8,
    pub bold: bool,
    pub italic: bool,
    pub rgb: [u8; 3],
    pub align: u8,
    pub width: u16,
}
impl Default for BoxStyle {
    fn default() -> Self {
        Self {
            family: 0,
            size: 14,
            bold: false,
            italic: false,
            rgb: [0; 3],
            align: 0,
            width: 0,
        }
    }
}
impl BoxStyle {
    pub fn encode(self) -> String {
        let [r, g, b] = self.rgb;
        format!(
            "{} {} {} {} {r} {g} {b} {} {}",
            self.family, self.size, self.bold as u8, self.italic as u8, self.align, self.width
        )
    }
    pub fn decode(s: &str) -> Option<Self> {
        let mut parts = s.split_whitespace();
        let mut next = || parts.next()?.parse::<u8>().ok();
        let (family, size, bold, italic) = (next()?, next()?, next()?, next()?);
        let rgb = [next()?, next()?, next()?];
        let align = next()?;
        let width = parts.next()?.parse().ok()?;
        (family < 3
            && (6..=96).contains(&size)
            && bold <= 1
            && italic <= 1
            && align < 3
            && parts.next().is_none())
        .then_some(Self {
            family,
            size,
            bold: bold != 0,
            italic: italic != 0,
            rgb,
            align,
            width,
        })
    }
    pub fn accepts(s: &str) -> bool {
        s.chars()
            .all(|c| c.is_ascii_graphic() || matches!(c, ' ' | '\n'))
    }
}

impl Pdf {
    pub(super) fn box_style(&self, h: Handle) -> ResultOf<Option<BoxStyle>> {
        let lib = &self.lib;
        unsafe {
            let read = api!(
                lib,
                FPDFAnnot_GetStringValue,
                unsafe extern "C" fn(Handle, *const i8, *mut u16, u32) -> u32
            );
            let mut buf = [0u16; 64];
            let n = read(h, c"RuneRSText1".as_ptr(), buf.as_mut_ptr(), 128);
            if !(4..=128).contains(&n) {
                return Ok(None);
            }
            Ok(BoxStyle::decode(&String::from_utf16_lossy(
                &buf[..n as usize / 2 - 1],
            )))
        }
    }

    pub(super) fn attach_text(
        &self,
        doc: Handle,
        h: Handle,
        [x, y]: [f32; 2],
        [a, b]: [[f32; 2]; 2],
        text: &str,
        style: BoxStyle,
    ) -> ResultOf<()> {
        if !BoxStyle::accepts(text) || BoxStyle::decode(&style.encode()) != Some(style) {
            return Err("Use printable ASCII text and a supported style.");
        }
        self.set_note(h, text)?;
        let lib = &self.lib;
        let size = style.size as f32;
        let fonts = [
            [
                "Helvetica",
                "Helvetica-Bold",
                "Helvetica-Oblique",
                "Helvetica-BoldOblique",
            ],
            [
                "Times-Roman",
                "Times-Bold",
                "Times-Italic",
                "Times-BoldItalic",
            ],
            [
                "Courier",
                "Courier-Bold",
                "Courier-Oblique",
                "Courier-BoldOblique",
            ],
        ];
        let name = CString::new(
            fonts[style.family as usize][style.bold as usize + 2 * style.italic as usize],
        )
        .unwrap();
        unsafe {
            let create = api!(
                lib,
                FPDFPageObj_NewTextObj,
                unsafe extern "C" fn(Handle, *const i8, f32) -> Handle
            );
            let destroy = api!(lib, FPDFPageObj_Destroy, unsafe extern "C" fn(Handle));
            let set = api!(
                lib,
                FPDFText_SetText,
                unsafe extern "C" fn(Handle, *const u16) -> i32
            );
            let bounds = api!(
                lib,
                FPDFPageObj_GetBounds,
                unsafe extern "C" fn(Handle, *mut f32, *mut f32, *mut f32, *mut f32) -> i32
            );
            let fill = api!(
                lib,
                FPDFPageObj_SetFillColor,
                unsafe extern "C" fn(Handle, u32, u32, u32, u32) -> i32
            );
            let transform = api!(
                lib,
                FPDFPageObj_Transform,
                unsafe extern "C" fn(Handle, f64, f64, f64, f64, f64, f64)
            );
            let rect = api!(
                lib,
                FPDFAnnot_SetRect,
                unsafe extern "C" fn(Handle, *const f32) -> i32
            );
            let append = api!(
                lib,
                FPDFAnnot_AppendObject,
                unsafe extern "C" fn(Handle, Handle) -> i32
            );
            let meta = api!(
                lib,
                FPDFAnnot_SetStringValue,
                unsafe extern "C" fn(Handle, *const i8, *const u16) -> i32
            );
            let make = |s: &str| {
                let ptr = create(doc, name.as_ptr(), size);
                if ptr.is_null() {
                    return Err("Cannot create PDF text.");
                }
                let obj = Owned(ptr, destroy);
                required(set(
                    ptr,
                    s.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr(),
                ))?;
                let (mut l, mut bottom, mut r, mut top) = (0., 0., 0., 0.);
                required(bounds(ptr, &mut l, &mut bottom, &mut r, &mut top))?;
                Ok((obj, l, r - l, bottom, top))
            };
            let mut lines = Vec::new();
            let mut width = style.width as f32;
            let mut top = f32::MIN;
            let mut bottom = f32::MAX;
            let mut base = 0.;
            for hard in text.split('\n') {
                let mut rest = hard;
                loop {
                    if lines.len() >= 256 {
                        return Err("Use fewer than 257 lines per box.");
                    }
                    let mut line = rest;
                    rest = "";
                    if style.width > 0
                        && !line.trim().is_empty()
                        && make(line)?.2 > style.width as f32
                    {
                        // Find the longest fitting word boundary. Keep long words intact.
                        let ends: Vec<_> = line
                            .match_indices(' ')
                            .map(|(i, _)| i)
                            .filter(|&i| i > 0)
                            .collect();
                        if !ends.is_empty() {
                            let (mut lo, mut hi) = (0, ends.len());
                            while lo + 1 < hi {
                                let mid = (lo + hi) / 2;
                                if make(&line[..ends[mid]])?.2 <= style.width as f32 {
                                    lo = mid
                                } else {
                                    hi = mid
                                }
                            }
                            (line, rest) = line.split_at(ends[lo]);
                            rest = rest.trim_start();
                        }
                    }
                    if !line.trim().is_empty() {
                        let (obj, l, w, low, high) = make(line)?;
                        width = width.max(w);
                        top = top.max(base + high);
                        bottom = bottom.min(base + low);
                        lines.push((obj, l, w, base));
                    }
                    base -= size * 1.3;
                    if rest.is_empty() {
                        break;
                    }
                }
            }
            let height = top - bottom;
            if width <= 0.
                || height <= 0.
                || width > (a[0] - b[0]).abs()
                || height > (a[1] - b[1]).abs()
            {
                return Err("Text exceeds the page. Reduce the size or wrap the text.");
            }
            let left = x.min(a[0].max(b[0]) - width).max(a[0].min(b[0]));
            let y = y.max(a[1].min(b[1]) + height).min(a[1].max(b[1]));
            // PDFium fixes the appearance's bounding box at first append.
            required(rect(h, [left, y, left + width, y - height].as_ptr()))?;
            let [r, g, b] = style.rgb.map(u32::from);
            for (obj, l, w, base) in lines {
                required(fill(obj.0, r, g, b, 255))?;
                let dx = left - l + (width - w) * style.align as f32 * 0.5;
                transform(obj.0, 1., 0., 0., 1., dx as f64, (base + y - top) as f64);
                required(append(h, obj.0))?;
                std::mem::forget(obj); // annotation owns this object now
            }
            let encoded = style.encode().encode_utf16().chain([0]).collect::<Vec<_>>();
            required(meta(h, c"RuneRSText1".as_ptr(), encoded.as_ptr()))?;
            let shared = format!("U0 A{} W{}", style.align, style.width)
                .encode_utf16()
                .chain([0])
                .collect::<Vec<_>>();
            required(meta(h, c"RuneStyle".as_ptr(), shared.as_ptr()))
        }
    }
}
