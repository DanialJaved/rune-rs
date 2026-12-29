//! PNG stamps. Edits share the decoded source and never depend on the input file again.
use super::{
    annotations::{Owned, required},
    *,
};
use std::{io::BufReader, path::Path, sync::Arc};
type ResultOf<T> = Result<T, &'static str>;
#[derive(Clone, Debug, PartialEq)]
pub struct Picture(Arc<image::RgbaImage>);
fn dimensions(w: u32, h: u32) -> ResultOf<()> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w as u64 * h as u64 > 16_777_216 {
        Err("Picture exceeds 8192 pixels per side or 16 megapixels.")
    } else {
        Ok(())
    }
}
impl Picture {
    pub fn open(path: &Path) -> ResultOf<Self> {
        Self::from_rgba(Self::decode(path)?)
    }
    pub fn decode(path: &Path) -> ResultOf<image::RgbaImage> {
        let file = std::fs::File::open(path).map_err(|_| "Cannot open picture.")?;
        let mut reader =
            image::ImageReader::with_format(BufReader::new(file), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        use image::ImageDecoder;
        let decoder = reader.into_decoder().map_err(|_| "Cannot read PNG.")?;
        let (w, h) = decoder.dimensions();
        dimensions(w, h)?;
        let pixels = image::DynamicImage::from_decoder(decoder)
            .map_err(|_| "Cannot decode PNG.")?
            .into_rgba8();
        if pixels.pixels().all(|p| p[3] == 0) {
            return Err("Picture is fully transparent.");
        }
        Ok(pixels)
    }
    pub fn from_rgba(mut pixels: image::RgbaImage) -> ResultOf<Self> {
        dimensions(pixels.width(), pixels.height())?;
        for p in pixels.pixels_mut() {
            p.0.swap(0, 2);
        }
        Ok(Self(Arc::new(pixels)))
    }
}
impl Pdf {
    pub(super) fn is_picture(&self, h: Handle) -> ResultOf<bool> {
        let lib = &self.lib;
        unsafe {
            let read = api!(
                lib,
                FPDFAnnot_GetStringValue,
                unsafe extern "C" fn(Handle, *const i8, *mut u16, u32) -> u32
            );
            let mut buf = [0u16; 2];
            Ok(read(h, c"RuneRSPicture".as_ptr(), buf.as_mut_ptr(), 4) == 4 && buf[0] == 49)
        }
    }
    pub(super) fn picture_bitmap(&self, pic: &Picture) -> ResultOf<Owned> {
        let lib = &self.lib;
        let (w, h) = pic.0.dimensions();
        unsafe {
            let create = api!(
                lib,
                FPDFBitmap_CreateEx,
                unsafe extern "C" fn(i32, i32, i32, Handle, i32) -> Handle
            );
            let destroy = api!(lib, FPDFBitmap_Destroy, unsafe extern "C" fn(Handle));
            let ptr = create(
                w as i32,
                h as i32,
                4,
                pic.0.as_ptr() as Handle,
                w as i32 * 4,
            );
            if ptr.is_null() {
                return Err("Cannot allocate picture.");
            }
            Ok(Owned(ptr, destroy))
        }
    }
    pub(super) fn read_picture(&self, doc: Handle, page: Handle, index: i32) -> ResultOf<Owned> {
        let lib = &self.lib;
        unsafe {
            let get = api!(
                lib,
                FPDFPage_GetAnnot,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let close = api!(lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
            let object = api!(
                lib,
                FPDFAnnot_GetObject,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let size = api!(
                lib,
                FPDFImageObj_GetImagePixelSize,
                unsafe extern "C" fn(Handle, *mut u32, *mut u32) -> i32
            );
            let matrix = api!(
                lib,
                FPDFPageObj_SetMatrix,
                unsafe extern "C" fn(Handle, *const f32) -> i32
            );
            let render = api!(
                lib,
                FPDFImageObj_GetRenderedBitmap,
                unsafe extern "C" fn(Handle, Handle, Handle) -> Handle
            );
            let destroy = api!(lib, FPDFBitmap_Destroy, unsafe extern "C" fn(Handle));
            let h = get(page, index);
            if h.is_null() {
                return Err("Cannot open picture.");
            }
            let _guard = Owned(h, close);
            let obj = object(h, 0);
            if obj.is_null() {
                return Err("Cannot read picture.");
            }
            let (mut w, mut height) = (0, 0);
            required(size(obj, &mut w, &mut height))?;
            dimensions(w, height)?;
            // This candidate stamp will be removed. Render at source resolution with its soft mask.
            required(matrix(
                obj,
                [w as f32, 0., 0., height as f32, 0., 0.].as_ptr(),
            ))?;
            let ptr = render(doc, page, obj);
            if ptr.is_null() {
                return Err("Cannot recover picture pixels.");
            }
            Ok(Owned(ptr, destroy))
        }
    }
    pub(super) fn attach_picture(
        &self,
        doc: Handle,
        page: Handle,
        h: Handle,
        [x, y]: [f32; 2],
        [a, b]: [[f32; 2]; 2],
        width: f32,
        bitmap: Owned,
    ) -> ResultOf<()> {
        let lib = &self.lib;
        unsafe {
            let w = api!(
                lib,
                FPDFBitmap_GetWidth,
                unsafe extern "C" fn(Handle) -> i32
            );
            let height = api!(
                lib,
                FPDFBitmap_GetHeight,
                unsafe extern "C" fn(Handle) -> i32
            );
            let create = api!(
                lib,
                FPDFPageObj_NewImageObj,
                unsafe extern "C" fn(Handle) -> Handle
            );
            let destroy = api!(lib, FPDFPageObj_Destroy, unsafe extern "C" fn(Handle));
            let set = api!(
                lib,
                FPDFImageObj_SetBitmap,
                unsafe extern "C" fn(*const Handle, i32, Handle, Handle) -> i32
            );
            let matrix = api!(
                lib,
                FPDFPageObj_SetMatrix,
                unsafe extern "C" fn(Handle, *const f32) -> i32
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
            let ratio = height(bitmap.0) as f32 / w(bitmap.0) as f32;
            let dx = width
                .min((a[0] - b[0]).abs())
                .min((a[1] - b[1]).abs() / ratio);
            let dy = dx * ratio;
            if dx < 1. || dy < 1. || !dy.is_finite() {
                return Err("Picture is too narrow.");
            }
            let left = x.min(a[0].max(b[0]) - dx).max(a[0].min(b[0]));
            let top = y.max(a[1].min(b[1]) + dy).min(a[1].max(b[1]));
            required(rect(h, [left, top, left + dx, top - dy].as_ptr()))?;
            let ptr = create(doc);
            if ptr.is_null() {
                return Err("Cannot create picture.");
            }
            let guard = Owned(ptr, destroy);
            required(set(&page, 1, ptr, bitmap.0))?;
            required(matrix(ptr, [dx, 0., 0., dy, left, top - dy].as_ptr()))?;
            required(append(h, ptr))?;
            std::mem::forget(guard);
            required(meta(h, c"RuneRSPicture".as_ptr(), [49, 0].as_ptr()))
        }
    }
}
