use super::*;
use annotations::{Temporary, stamp};

#[derive(Clone)]
pub struct Export {
    pub page: i32,
    pub rotation: i32,
    pub long_edge: u32,
    pub path: PathBuf,
}

impl Pdf {
    pub(super) fn export_png(&mut self, export: &Export) -> Result<[usize; 2], &'static str> {
        let dest = &export.path;
        if dest.exists() || dest == &self.path {
            return Err("Choose a new filename. Existing files are never replaced.");
        }
        if !dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            return Err("Choose a .png filename.");
        }
        if self.doc.is_null() || self.original.is_none() || stamp(&self.path) != self.original {
            return Err("Source unavailable or changed on disk. Reopen the PDF before exporting.");
        }
        unsafe {
            let lib = &self.lib;
            let permissions = api!(
                lib,
                FPDF_GetDocPermissions,
                unsafe extern "C" fn(Handle) -> u32
            );
            if permissions(self.doc) & 16 == 0 {
                return Err("This document restricts copying.");
            }
        }
        // Render the live PDF directly. Skip text and hit testing as for thumbnails.
        let raster = self.render(&Request {
            path: self.path.clone(),
            page: export.page,
            rotation: export.rotation,
            bounds: [export.long_edge; 2],
            thumbnail: true,
        })?;
        let [w, h] = raster.size;
        let (tmp, file) = Temporary::create(dest)?;
        let mut encoder = png::Encoder::new(&file, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|_| "Could not start the PNG.")?;
        writer
            .write_image_data(&raster.rgba)
            .map_err(|_| "Could not write image data.")?;
        writer.finish().map_err(|_| "Could not finish the PNG.")?;
        file.sync_all()
            .map_err(|_| "Could not flush the PNG to disk.")?;
        drop(file);
        tmp.publish(dest)?;
        Ok(raster.size)
    }
}
