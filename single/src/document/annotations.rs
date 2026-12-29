//! Worker-only PDFium annotation calls. Device coordinates are normalized
//! against the page as displayed at the time of each gesture.
use super::*;
use std::{fs::File, io::Write, path::Path};
type ResultOf<T> = Result<T, &'static str>;
type Pt = [f32; 2];
const GRID: i32 = 100000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Kind {
    Note = 1,
    Text = 13,
    Picture = 100, // also a PDF stamp (13)
    Highlight = 9,
    Underline = 10,
    Strike = 12,
    Ink = 15,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Text => "Text box",
            Self::Picture => "Picture",
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::Strike => "Strikeout",
            Self::Ink => "Pen",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub rgb: [u8; 3],
    pub opacity: u8,
    pub width: f32,
}
impl Change {
    pub fn assembly(&self) -> bool {
        matches!(self, Self::MovePages(_) | Self::Blank(..))
    }
}
impl Paint {
    fn rgba(self) -> [u8; 4] {
        let [r, g, b] = self.rgb;
        [r, g, b, (self.opacity as f32 * 2.55).round() as u8]
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub index: i32,
    pub kind: Kind,
    pub bounds: [f32; 4],
    pub contents: String,
    pub locked: bool,
    pub rgba: Option<[u8; 4]>,
    pub style: Option<BoxStyle>,
    pub anchor: Pt,
    pub line_end: Pt,
    pub ink_width: Option<f32>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    // Edit.page is the block's first index after removal.
    MovePages(Vec<i32>),
    Blank(i32, Pt),
    Fill(i32, String, Fill),
    Markup(Kind, Vec<[f32; 4]>, Paint),
    Ink(Vec<Pt>, Paint),
    Note(Pt, String),
    EditNote(i32, String),
    Text(Option<i32>, Pt, String, BoxStyle),
    Picture(Pt, Picture),
    PlacePicture(i32, Pt, f32),
    Delete(i32, Kind),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub page: i32,
    pub rotation: i32,
    pub change: Change,
}

pub(super) struct Owned(pub(super) Handle, pub(super) unsafe extern "C" fn(Handle));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
pub(super) fn required(ok: i32) -> ResultOf<()> {
    if ok == 0 {
        Err("PDFium rejected this annotation.")
    } else {
        Ok(())
    }
}
fn from_device(lib: &Library, page: Handle, rot: i32, pt: Pt) -> ResultOf<Pt> {
    unsafe {
        let convert = api!(
            lib,
            FPDF_DeviceToPage,
            unsafe extern "C" fn(
                Handle,
                i32,
                i32,
                i32,
                i32,
                i32,
                i32,
                i32,
                *mut f64,
                *mut f64,
            ) -> i32
        );
        let unit = |v: f32| (v.clamp(0., 1.) * GRID as f32).round() as i32;
        let (mut x, mut y) = (0., 0.);
        required(convert(
            page,
            0,
            0,
            GRID,
            GRID,
            rot,
            unit(pt[0]),
            unit(pt[1]),
            &mut x,
            &mut y,
        ))?;
        Ok([x as f32, y as f32])
    }
}
impl Pdf {
    pub(super) fn page_handle(&self, doc: Handle, index: i32) -> ResultOf<Owned> {
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDF_LoadPage,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let close = api!(lib, FPDF_ClosePage, unsafe extern "C" fn(Handle));
            let p = load(doc, index);
            if p.is_null() {
                return Err("Cannot load annotation page.");
            }
            Ok(Owned(p, close))
        }
    }
    fn load_copy(&self, path: &Path) -> ResultOf<Owned> {
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDF_LoadDocument,
                unsafe extern "C" fn(*const i8, *const i8) -> Handle
            );
            let close = api!(lib, FPDF_CloseDocument, unsafe extern "C" fn(Handle));
            let name =
                CString::new(path.to_str().ok_or("Invalid path")?).map_err(|_| "Invalid path")?;
            let doc = load(name.as_ptr(), std::ptr::null());
            if doc.is_null() {
                return Err("Could not reopen the PDF.");
            }
            Ok(Owned(doc, close))
        }
    }
    pub(super) fn marks(&self, page: Handle, rotation: i32) -> ResultOf<Vec<Mark>> {
        // All handles stay on the owning worker. Rect is left, top, right, bottom.
        unsafe {
            let lib = &self.lib;
            let count = api!(
                lib,
                FPDFPage_GetAnnotCount,
                unsafe extern "C" fn(Handle) -> i32
            );
            let get = api!(
                lib,
                FPDFPage_GetAnnot,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let close = api!(lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
            let subtype = api!(
                lib,
                FPDFAnnot_GetSubtype,
                unsafe extern "C" fn(Handle) -> i32
            );
            let rect = api!(
                lib,
                FPDFAnnot_GetRect,
                unsafe extern "C" fn(Handle, *mut f32) -> i32
            );
            let flags = api!(lib, FPDFAnnot_GetFlags, unsafe extern "C" fn(Handle) -> i32);
            let string = api!(
                lib,
                FPDFAnnot_GetStringValue,
                unsafe extern "C" fn(Handle, *const i8, *mut u16, u32) -> u32
            );
            let convert = api!(
                lib,
                FPDF_PageToDevice,
                unsafe extern "C" fn(
                    Handle,
                    i32,
                    i32,
                    i32,
                    i32,
                    i32,
                    f64,
                    f64,
                    *mut i32,
                    *mut i32,
                ) -> i32
            );
            let point = |x: f32, y: f32| -> ResultOf<Pt> {
                let (mut a, mut b) = (0, 0);
                required(convert(
                    page, 0, 0, GRID, GRID, rotation, x as f64, y as f64, &mut a, &mut b,
                ))?;
                Ok([a as f32 / GRID as f32, b as f32 / GRID as f32])
            };
            let color = api!(
                lib,
                FPDFAnnot_GetColor,
                unsafe extern "C" fn(Handle, i32, *mut u32, *mut u32, *mut u32, *mut u32) -> i32
            );
            let border = api!(
                lib,
                FPDFAnnot_GetBorder,
                unsafe extern "C" fn(Handle, *mut f32, *mut f32, *mut f32) -> i32
            );
            let mut out = vec![];
            for index in 0..count(page) {
                let h = get(page, index);
                if h.is_null() {
                    continue;
                }
                let _guard = Owned(h, close);
                let mut style = None;
                let kind = match subtype(h) {
                    13 => {
                        style = self.box_style(h)?;
                        if style.is_some() {
                            Kind::Text
                        } else if self.is_picture(h)? {
                            Kind::Picture
                        } else {
                            continue;
                        }
                    }
                    1 => Kind::Note,
                    9 => Kind::Highlight,
                    10 => Kind::Underline,
                    12 => Kind::Strike,
                    15 => Kind::Ink,
                    _ => continue,
                };
                let mut r = [0f32; 4];
                if rect(h, r.as_mut_ptr()) == 0 {
                    continue;
                }
                let [x, y] = point(r[0], r[1])?;
                let [u, v] = point(r[2], r[3])?;
                let key = c"Contents".as_ptr();
                let len = string(h, key, std::ptr::null_mut(), 0);
                let contents = if (2..=131072).contains(&len) {
                    let mut buf = vec![0u16; len as usize / 2];
                    string(h, key, buf.as_mut_ptr(), len & !1);
                    String::from_utf16_lossy(&buf).trim_end_matches('\0').into()
                } else {
                    String::new()
                };
                let (mut red, mut green, mut blue, mut alpha) = (0, 0, 0, 0);
                let rgba = (color(h, 0, &mut red, &mut green, &mut blue, &mut alpha) != 0)
                    .then_some([red as u8, green as u8, blue as u8, alpha as u8]);
                let (mut rx, mut ry, mut width) = (0., 0., 0.);
                let ink_width = (kind == Kind::Ink && border(h, &mut rx, &mut ry, &mut width) != 0)
                    .then_some(width);
                out.push(Mark {
                    anchor: [x, y],
                    line_end: if style.is_some() || kind == Kind::Picture {
                        point(r[2], r[1])?
                    } else {
                        [u, v]
                    },
                    style,
                    rgba,
                    ink_width,
                    index,
                    kind,
                    bounds: [x.min(u), y.min(v), x.max(u), y.max(v)],
                    contents,
                    locked: len > 131072 || flags(h) & (64 | 128 | 512) != 0,
                });
            }
            Ok(out)
        }
    }
    pub(super) fn set_note(&self, h: Handle, text: &str) -> ResultOf<()> {
        if text.contains('\0') || text.trim().is_empty() || text.chars().count() > 8000 {
            return Err("Invalid annotation text.");
        }
        let lib = &self.lib;
        unsafe {
            let set = api!(
                lib,
                FPDFAnnot_SetStringValue,
                unsafe extern "C" fn(Handle, *const i8, *const u16) -> i32
            );
            let value: Vec<u16> = text.encode_utf16().chain([0]).collect();
            required(set(h, c"Contents".as_ptr(), value.as_ptr()))
        }
    }
    fn apply(
        &self,
        doc: Handle,
        edit: &Edit,
        changed: &mut std::collections::BTreeSet<i32>,
    ) -> ResultOf<()> {
        let page = self.page_handle(doc, edit.page)?;
        let p = page.0;
        let lib = &self.lib;
        let point = |pt| from_device(lib, p, edit.rotation, pt);
        unsafe {
            let mut pixels = None;
            let kind = match &edit.change {
                Change::Blank(..) | Change::MovePages(_) => unreachable!(),
                Change::Fill(..) => return self.fill_group(doc, p, edit, changed),
                Change::Picture(..) => Kind::Picture,
                Change::PlacePicture(index, ..) => {
                    if !self
                        .marks(p, edit.rotation)?
                        .iter()
                        .any(|m| m.index == *index && m.kind == Kind::Picture && !m.locked)
                    {
                        return Err("Picture unavailable or locked.");
                    }
                    pixels = Some(self.read_picture(doc, p, *index)?);
                    let remove = api!(
                        lib,
                        FPDFPage_RemoveAnnot,
                        unsafe extern "C" fn(Handle, i32) -> i32
                    );
                    required(remove(p, *index))?;
                    Kind::Picture
                }
                Change::EditNote(index, text) => {
                    if !self
                        .marks(p, edit.rotation)?
                        .iter()
                        .any(|m| m.index == *index && m.kind == Kind::Note && !m.locked)
                    {
                        return Err("Note unavailable or locked.");
                    }
                    let get = api!(
                        lib,
                        FPDFPage_GetAnnot,
                        unsafe extern "C" fn(Handle, i32) -> Handle
                    );
                    let close = api!(lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
                    let h = get(p, *index);
                    if h.is_null() {
                        return Err("Cannot open note.");
                    }
                    let _guard = Owned(h, close);
                    self.set_note(h, text)?;
                    if !self
                        .marks(p, edit.rotation)?
                        .iter()
                        .any(|m| m.index == *index && m.contents == *text)
                    {
                        return Err("Cannot verify note text.");
                    }
                    return Ok(());
                }
                Change::Delete(index, kind) => {
                    if !self
                        .marks(p, edit.rotation)?
                        .iter()
                        .any(|m| m.index == *index && m.kind == *kind && !m.locked)
                    {
                        return Err("Annotation unavailable or locked.");
                    }
                    let remove = api!(
                        lib,
                        FPDFPage_RemoveAnnot,
                        unsafe extern "C" fn(Handle, i32) -> i32
                    );
                    return required(remove(p, *index));
                }
                Change::Markup(k, ..) => *k,
                Change::Ink(..) => Kind::Ink,
                Change::Note(..) => Kind::Note,
                Change::Text(index, ..) => {
                    if let Some(index) = index {
                        if !self
                            .marks(p, edit.rotation)?
                            .iter()
                            .any(|m| m.index == *index && m.kind == Kind::Text && !m.locked)
                        {
                            return Err("Text box unavailable or locked.");
                        }
                        let remove = api!(
                            lib,
                            FPDFPage_RemoveAnnot,
                            unsafe extern "C" fn(Handle, i32) -> i32
                        );
                        required(remove(p, *index))?;
                    }
                    Kind::Text
                }
            };
            let create = api!(
                lib,
                FPDFPage_CreateAnnot,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let close = api!(lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
            let set_rect = api!(
                lib,
                FPDFAnnot_SetRect,
                unsafe extern "C" fn(Handle, *const f32) -> i32
            );
            let set_color = api!(
                lib,
                FPDFAnnot_SetColor,
                unsafe extern "C" fn(Handle, i32, u32, u32, u32, u32) -> i32
            );
            let flags = api!(
                lib,
                FPDFAnnot_SetFlags,
                unsafe extern "C" fn(Handle, i32) -> i32
            );
            let h = create(
                p,
                if kind == Kind::Picture {
                    13
                } else {
                    kind as i32
                },
            );
            if h.is_null() {
                return Err("Cannot create annotation.");
            }
            let _guard = Owned(h, close);
            let [red, green, blue, alpha] = match &edit.change {
                Change::Ink(_, paint) | Change::Markup(_, _, paint) => paint.rgba(),
                _ => [255, 191, 35, 255],
            }
            .map(u32::from);
            required(flags(h, 4))?;
            if kind == Kind::Picture {
                let (pos, width, bitmap) = match &edit.change {
                    Change::Picture(pos, pic) => (*pos, 144., self.picture_bitmap(pic)?),
                    Change::PlacePicture(_, pos, width) => {
                        (*pos, *width, pixels.ok_or("Missing picture.")?)
                    }
                    _ => unreachable!(),
                };
                return self.attach_picture(
                    doc,
                    p,
                    h,
                    point(pos)?,
                    [point([0., 0.])?, point([1., 1.])?],
                    width,
                    bitmap,
                );
            }
            if let Change::Text(_, pos, text, style) = &edit.change {
                return self.attach_text(
                    doc,
                    h,
                    point(*pos)?,
                    [point([0., 0.])?, point([1., 1.])?],
                    text,
                    *style,
                );
            }
            required(set_color(h, 0, red, green, blue, alpha))?;
            let mut bounds = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
            let mut include = |[x, y]: Pt| {
                bounds[0] = bounds[0].min(x);
                bounds[1] = bounds[1].max(y);
                bounds[2] = bounds[2].max(x);
                bounds[3] = bounds[3].min(y);
            };
            match &edit.change {
                Change::Markup(_, lines, _) => {
                    if lines.is_empty() {
                        return Err("Select some text first.");
                    }
                    let append = api!(
                        lib,
                        FPDFAnnot_AppendAttachmentPoints,
                        unsafe extern "C" fn(Handle, *const f32) -> i32
                    );
                    for &[x, y, u, v] in lines {
                        let a = point([x, y])?;
                        let b = point([u, v])?;
                        include(a);
                        include(b);
                        let (l, r, t, b) = (
                            a[0].min(b[0]),
                            a[0].max(b[0]),
                            a[1].max(b[1]),
                            a[1].min(b[1]),
                        );
                        required(append(h, [l, t, r, t, l, b, r, b].as_ptr()))?;
                    }
                }
                Change::Ink(points, paint) => {
                    let width = paint.width.clamp(1., 12.);
                    let add = api!(
                        lib,
                        FPDFAnnot_AddInkStroke,
                        unsafe extern "C" fn(Handle, *const Pt, usize) -> i32
                    );
                    let border = api!(
                        lib,
                        FPDFAnnot_SetBorder,
                        unsafe extern "C" fn(Handle, f32, f32, f32) -> i32
                    );
                    let pts = points
                        .iter()
                        .copied()
                        .map(point)
                        .collect::<ResultOf<Vec<_>>>()?;
                    for &[x, y] in &pts {
                        include([x - width, y - width]);
                        include([x + width, y + width]);
                    }
                    required(border(h, 0., 0., width))?;
                    if pts.len() < 2 || add(h, pts.as_ptr(), pts.len()) < 0 {
                        return Err("Ink stroke rejected.");
                    }
                }
                Change::Note(pos, text) => {
                    let [x, y] = point(*pos)?;
                    include([x - 10., y - 10.]);
                    include([x + 10., y + 10.]);
                    self.set_note(h, text)?;
                }
                Change::Fill(..)
                | Change::Blank(..)
                | Change::MovePages(_)
                | Change::Picture(..)
                | Change::PlacePicture(..)
                | Change::Text(..)
                | Change::Delete(..)
                | Change::EditNote(..) => unreachable!(),
            }
            required(set_rect(h, bounds.as_ptr()))
        }
    }
    // Rebuild on an independent handle. A failed operation leaves the original
    // worker document and the previously displayed annotation history intact.
    pub(super) fn revise(&mut self, edits: &[Edit]) -> ResultOf<()> {
        if stamp(&self.path) != self.original || self.original.is_none() {
            return Err("Source changed on disk. Reopen before editing.");
        }
        let mut candidate = self.load_copy(&self.path)?;
        unsafe {
            let lib = &self.lib;
            let permissions = api!(
                lib,
                FPDF_GetDocPermissions,
                unsafe extern "C" fn(Handle) -> u32
            );
            let allowed = permissions(candidate.0);
            if allowed & (32 | 256) == 0
                && edits.iter().any(|e| matches!(e.change, Change::Fill(..)))
            {
                return Err("Form filling is restricted.");
            }
            if allowed & (8 | 1024) == 0 && edits.iter().any(|e| e.change.assembly()) {
                return Err("This document restricts page assembly.");
            }
            if allowed & 32 == 0
                && edits
                    .iter()
                    .any(|e| !matches!(e.change, Change::Fill(..)) && !e.change.assembly())
            {
                return Err("This document restricts annotations.");
            }
            let signatures = api!(
                lib,
                FPDF_GetSignatureCount,
                unsafe extern "C" fn(Handle) -> i32
            );
            if signatures(candidate.0) > 0 {
                return Err("Editing digitally signed PDFs is unavailable.");
            }
        }
        let mut changed = std::collections::BTreeSet::new();
        let mut reordered = false;
        for edit in edits {
            if let Change::Blank(_, [w, h]) = edit.change {
                unsafe {
                    let lib = &self.lib;
                    let count = api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32);
                    let total = count(candidate.0);
                    if !(1..=total).contains(&edit.page)
                        || ![w, h].iter().all(|v| v.is_finite() && *v > 0.)
                    {
                        return Err("Invalid blank page.");
                    }
                    let new = api!(
                        lib,
                        FPDFPage_New,
                        unsafe extern "C" fn(Handle, i32, f64, f64) -> Handle
                    );
                    let close = api!(lib, FPDF_ClosePage, unsafe extern "C" fn(Handle));
                    let size = api!(
                        lib,
                        FPDF_GetPageSizeByIndexF,
                        unsafe extern "C" fn(Handle, i32, *mut f32) -> i32
                    );
                    let page = new(candidate.0, edit.page, w.into(), h.into());
                    if page.is_null() {
                        return Err("PDFium could not insert a blank page.");
                    }
                    close(page);
                    let mut actual = [0.; 2];
                    if count(candidate.0) != total + 1
                        || size(candidate.0, edit.page, actual.as_mut_ptr()) == 0
                        || actual != [w, h]
                    {
                        return Err("Blank page verification failed.");
                    }
                    changed.extend(0..=total);
                    reordered = true;
                }
            } else if let Change::MovePages(indices) = &edit.change {
                unsafe {
                    let lib = &self.lib;
                    let count = api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32);
                    let total = count(candidate.0);
                    if indices.is_empty()
                        || indices.iter().any(|n| !(0..total).contains(n))
                        || indices.windows(2).any(|p| p[0] >= p[1])
                        || !(0..=total - indices.len() as i32).contains(&edit.page)
                    {
                        return Err("Invalid page move.");
                    }
                    let move_pages = api!(
                        lib,
                        FPDF_MovePages,
                        unsafe extern "C" fn(Handle, *const i32, u32, i32) -> i32
                    );
                    if move_pages(
                        candidate.0,
                        indices.as_ptr(),
                        indices.len() as u32,
                        edit.page,
                    ) == 0
                        || count(candidate.0) != total
                    {
                        return Err("PDFium could not move these pages.");
                    }
                    changed.extend(0..total);
                    reordered = true;
                }
            } else {
                changed.insert(edit.page);
                self.apply(candidate.0, edit, &mut changed)?;
            }
        }
        self.reordered = reordered;
        std::mem::swap(&mut self.doc, &mut candidate.0);
        self.changed = changed;
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn save_copy(&mut self, dest: &Path) -> ResultOf<()> {
        self.write_pdf(dest, None)
    }
    pub(super) fn write_pdf(&mut self, dest: &Path, pages: Option<&[i32]>) -> ResultOf<()> {
        if dest.exists() || dest == self.path {
            return Err("Choose a new filename. Existing files are never replaced.");
        }
        if !dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            return Err("Choose a .pdf filename.");
        }
        if self.original.is_none() || stamp(&self.path) != self.original {
            return Err("Source changed on disk. Copy was not saved.");
        }
        // PDFium builds /AP streams on render. Include edits on pages the
        // reader has scrolled away from before the latest history rebuild.
        for page in self.changed.clone() {
            self.render(&Request {
                path: self.path.clone(),
                page,
                rotation: 0,
                thumbnail: true,
                bounds: [64, 64],
            })?;
        }
        let (tmp, file) = Temporary::create(dest)?;
        let mut sink = Sink {
            version: 1,
            write: block,
            file,
        };
        unsafe {
            let lib = &self.lib;
            let save = api!(
                lib,
                FPDF_SaveAsCopy,
                unsafe extern "C" fn(Handle, *mut Sink, u32) -> i32
            );
            let count = api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32);
            let signed = api!(
                lib,
                FPDF_GetSignatureCount,
                unsafe extern "C" fn(Handle) -> i32
            );
            if signed(self.doc) > 0 {
                return Err("Saving digitally signed PDFs is unavailable.");
            }
            let extracted = if let Some(indices) = pages {
                let permissions = api!(
                    lib,
                    FPDF_GetDocPermissions,
                    unsafe extern "C" fn(Handle) -> u32
                );
                if permissions(self.doc) & 16 == 0 {
                    return Err("This document restricts copying.");
                }
                let total = count(self.doc);
                if indices.is_empty()
                    || indices.iter().any(|i| !(0..total).contains(i))
                    || indices.windows(2).any(|p| p[0] >= p[1])
                {
                    return Err("Invalid page selection.");
                }
                let create = api!(
                    lib,
                    FPDF_CreateNewDocument,
                    unsafe extern "C" fn() -> Handle
                );
                let close = api!(lib, FPDF_CloseDocument, unsafe extern "C" fn(Handle));
                let import = api!(
                    lib,
                    FPDF_ImportPagesByIndex,
                    unsafe extern "C" fn(Handle, Handle, *const i32, u32, i32) -> i32
                );
                let doc = create();
                if doc.is_null() {
                    return Err("Could not create the extraction PDF.");
                }
                let output = Owned(doc, close);
                if import(doc, self.doc, indices.as_ptr(), indices.len() as u32, 0) == 0 {
                    return Err("Could not extract the selected pages.");
                }
                Some(output)
            } else {
                None
            };
            let output = extracted.as_ref().map_or(self.doc, |d| d.0);
            if save(output, &mut sink, 2) == 0 {
                return Err("PDFium could not write the copy.");
            }
            sink.file
                .sync_all()
                .map_err(|_| "Could not finish writing the PDF.")?;
            drop(sink);
            let verify = self.load_copy(&tmp.0)?;
            if count(verify.0) != pages.map_or_else(|| count(self.doc), |p| p.len() as i32) {
                return Err("Page count verification failed.");
            }
            let pairs: Vec<_> = match pages {
                Some(indices) => indices
                    .iter()
                    .enumerate()
                    .map(|(i, &n)| (n, i as i32))
                    .collect(),
                None => self.changed.iter().map(|&n| (n, n)).collect(),
            };
            for (n, m) in pairs {
                if pages.is_some() || self.reordered {
                    let preview = |doc, page| {
                        self.render_doc(
                            doc,
                            &Request {
                                path: self.path.clone(),
                                page,
                                rotation: 0,
                                thumbnail: true,
                                bounds: [256; 2],
                            },
                        )
                    };
                    let a = preview(self.doc, n)?;
                    let b = preview(verify.0, m)?;
                    let size = api!(
                        lib,
                        FPDF_GetPageSizeByIndexF,
                        unsafe extern "C" fn(Handle, i32, *mut f32) -> i32
                    );
                    let mut src = [0.; 2];
                    let mut dst = [0.; 2];
                    if size(self.doc, n, src.as_mut_ptr()) == 0
                        || size(verify.0, m, dst.as_mut_ptr()) == 0
                        || src != dst
                        || a.size != b.size
                        || a.rgba != b.rgba
                    {
                        return Err("Page size or appearance changed. No PDF was published.");
                    }
                }
                let a = self.page_handle(self.doc, n)?;
                let b = self.page_handle(verify.0, m)?;
                if self.fields(self.doc, a.0, n)? != self.fields(verify.0, b.0, m)? {
                    return Err("The copy failed form verification.");
                }
                let expected = self.marks(a.0, 0)?;
                let actual = self.marks(b.0, 0)?;
                if expected.len() != actual.len()
                    || expected.iter().zip(actual).any(|(x, y)| {
                        x.kind != y.kind
                            || x.contents != y.contents
                            || x.rgba != y.rgba
                            || x.ink_width != y.ink_width
                            || x.style != y.style
                            || x.bounds
                                .iter()
                                .zip(y.bounds)
                                .any(|(a, b)| (a - b).abs() > 0.0001)
                    })
                {
                    return Err("The copy failed annotation verification.");
                }
            }
        }
        if stamp(&self.path) != self.original {
            return Err("Source changed during save.");
        }
        tmp.publish(dest)
    }
}
pub(super) struct Temporary(PathBuf);
impl Temporary {
    pub(super) fn create(dest: &Path) -> ResultOf<(Self, File)> {
        let tmp = dest.with_file_name(format!(
            ".rune-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let file =
            File::create_new(&tmp).map_err(|_| "Cannot create a temporary file in that folder.")?;
        Ok((Self(tmp), file))
    }
    pub(super) fn publish(self, dest: &Path) -> ResultOf<()> {
        // MoveFileW never replaces an existing destination, even if another
        // window created it between the initial check and publication.
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileW(
                wide(&self.0).as_ptr(),
                wide(dest).as_ptr(),
            )
        } == 0
        {
            return Err("Save failed. Choose an unused filename in a writable folder.");
        }
        Ok(())
    }
}
pub(super) fn stamp(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = path.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
#[repr(C)]
struct Sink {
    version: i32,
    write: unsafe extern "C" fn(*mut Sink, *const u8, u32) -> i32,
    file: File,
}
// FPDF_FILEWRITE is the prefix of Sink. PDFium calls this synchronously
// with a borrowed buffer which is valid only during the callback.
unsafe extern "C" fn block(sink: *mut Sink, data: *const u8, size: u32) -> i32 {
    if size == 0 {
        return 1;
    }
    if data.is_null() || sink.is_null() {
        return 0;
    }
    unsafe {
        (*sink)
            .file
            .write_all(std::slice::from_raw_parts(data, size as usize))
            .is_ok() as i32
    }
}

#[cfg(test)]
pub(super) fn round_trip(pdf: &mut Pdf) {
    let source = pdf.path.clone();
    let original = std::fs::read(&source).unwrap();
    let copy = PathBuf::from(format!(
        "target/annotation-roundtrip-{}-{}.pdf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut req = Request {
        path: source.clone(),
        page: 0,
        bounds: [480, 680],
        rotation: 0,
        thumbnail: false,
    };
    let clean = pdf.render(&req).unwrap();
    let paint = Paint {
        rgb: [34, 102, 221],
        opacity: 60,
        width: 5.5,
    };
    let mut changes = vec![];
    for (i, k) in [Kind::Highlight, Kind::Underline, Kind::Strike]
        .into_iter()
        .enumerate()
    {
        let y = 0.4 + i as f32 * 0.06;
        changes.push(Edit {
            page: 0,
            rotation: 0,
            change: Change::Markup(k, vec![[0.1, y, 0.5, y + 0.03]], paint),
        });
    }
    changes.push(Edit {
        page: 0,
        rotation: 1,
        change: Change::Ink(vec![[0.37, 0.1], [0.33, 0.2], [0.37, 0.5]], paint),
    });
    changes.push(Edit {
        page: 0,
        rotation: 2,
        change: Change::Note([0.3, 0.4], "Review — Å".into()),
    });
    pdf.revise(&changes).unwrap();
    assert!(pdf.save_copy(&source).is_err());
    let moved = copy.with_extension("moved.pdf");
    let mut reordered = changes.clone();
    reordered.push(Edit {
        page: 2,
        rotation: 0,
        change: Change::MovePages(vec![0, 2]),
    });
    pdf.revise(&reordered).unwrap();
    pdf.save_copy(&moved).unwrap();
    let reopened = pdf.load_copy(&moved).unwrap();
    assert_eq!(
        pdf.render_doc(
            reopened.0,
            &Request {
                page: 2,
                ..req.clone()
            }
        )
        .unwrap()
        .marks[4]
            .contents,
        "Review — Å"
    );
    pdf.revise(&changes).unwrap();
    let extracted = copy.with_extension("pages.pdf");
    for invalid in [&[][..], &[-1], &[4], &[2, 1], &[0, 0]] {
        assert!(pdf.write_pdf(&extracted, Some(invalid)).is_err());
        assert!(!extracted.exists());
    }
    pdf.write_pdf(&extracted, Some(&[0, 2])).unwrap();
    assert!(pdf.write_pdf(&extracted, Some(&[1])).is_err());
    let subset = pdf.load_copy(&extracted).unwrap();
    let first = pdf.render_doc(subset.0, &req).unwrap();
    assert_eq!(first.marks[4].contents, "Review — Å");
    assert!(
        pdf.render_doc(
            subset.0,
            &Request {
                page: 2,
                ..req.clone()
            }
        )
        .is_err()
    );
    pdf.save_copy(&copy).unwrap();
    assert!(pdf.save_copy(&copy).is_err());
    assert_eq!(std::fs::read(&source).unwrap(), original);
    req.path = copy.clone();
    let reopened = pdf.render(&req).unwrap();
    assert_eq!(reopened.marks.len(), 5);
    assert_eq!(reopened.marks[3].ink_width, Some(5.5));

    assert_eq!(reopened.marks[4].contents, "Review — Å");
    let zoomed = pdf
        .render(&Request {
            bounds: [1440, 2040],
            ..req.clone()
        })
        .unwrap();
    for mark in &reopened.marks {
        let [l, t, r, b] = mark.bounds;
        let pixels = (0..680)
            .flat_map(|y| (0..480).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let i = (y * 480 + x) * 4;
                (l..=r).contains(&(x as f32 / 480.))
                    && (t..=b).contains(&(y as f32 / 680.))
                    && clean.rgba[i..i + 3] != reopened.rgba[i..i + 3]
            })
            .count();
        assert!(pixels > 10, "Invisible {mark:?}");
        // Generated appearances can hide the PDF colour from GetColor.
        // Look for 60% blue over white in each reopened drawing.
        if mark.kind != Kind::Note {
            assert!(
                zoomed.rgba.chunks_exact(4).enumerate().any(|(i, c)| {
                    (l..=r).contains(&((i % 1440) as f32 / 1440.))
                        && (t..=b).contains(&((i / 1440) as f32 / 2040.))
                        && c[0].abs_diff(122) < 5
                        && c[1].abs_diff(163) < 5
                        && c[2].abs_diff(235) < 5
                }),
                "Unexpected colour {mark:?}"
            );
        }
    }
    assert!((reopened.marks[4].bounds[0] - 0.679).abs() < 0.01);
    let updated = copy.with_extension("edited.pdf");
    let edit = |index| Edit {
        page: 0,
        rotation: 3,
        change: Change::EditNote(index, "Tide\n海 🌊".into()),
    };
    assert!(pdf.revise(&[edit(0)]).is_err());
    pdf.revise(&[edit(4)]).unwrap();
    pdf.save_copy(&updated).unwrap();
    let mut expected = reopened.marks.clone();
    expected[4].contents = "Tide\n海 🌊".into();
    assert_eq!(
        pdf.render(&Request {
            path: updated,
            ..req.clone()
        })
        .unwrap()
        .marks,
        expected
    );
    assert_eq!(pdf.render(&req).unwrap().marks, reopened.marks);
    pdf.revise(&[Edit {
        page: 0,
        rotation: 0,
        change: Change::Delete(4, Kind::Note),
    }])
    .unwrap();
    assert_eq!(pdf.render(&req).unwrap().marks.len(), 4);
    pdf.revise(&[]).unwrap();
    assert_eq!(pdf.render(&req).unwrap().marks.len(), 5);
    pdf.open(&source).unwrap();
    let style = BoxStyle {
        rgb: [220, 30, 40],
        family: 1,
        italic: true,
        bold: true,
        align: 2,
        width: 95,
        ..Default::default()
    };
    let stamp = |index, words: &str| Edit {
        page: 0,
        rotation: 0,
        change: Change::Text(index, [0.25, 0.65], words.into(), style),
    };
    let words = "Low tide and high tide\nNext day";
    pdf.revise(&[stamp(None, words)]).unwrap();
    let stamped = copy.with_extension("text.pdf");
    pdf.save_copy(&stamped).unwrap();
    let raster = pdf
        .render(&Request {
            path: stamped.clone(),
            ..req.clone()
        })
        .unwrap();
    let m = &raster.marks[0];
    assert_eq!(m.style, Some(style));
    assert_eq!(m.contents, words);
    assert!(m.bounds[3] - m.bounds[1] > 0.05);
    assert!(
        raster
            .rgba
            .chunks_exact(4)
            .filter(|p| p[0] > 180 && p[1] < 80 && p[2] < 80)
            .count()
            > 40
    );
    assert!(pdf.revise(&[stamp(Some(0), "海")]).is_err());
    pdf.revise(&[stamp(Some(0), "Later")]).unwrap();
    let edited = copy.with_extension("restyled.pdf");
    pdf.save_copy(&edited).unwrap();
    let after = pdf
        .render(&Request {
            path: edited,
            ..req.clone()
        })
        .unwrap();
    assert_eq!(after.marks.len(), 1);
    assert_eq!(after.marks[0].contents, "Later");
    assert!(after.marks[0].bounds[3] < m.bounds[3]);
    assert_eq!(std::fs::read(&source).unwrap(), original);
    pdf.open(&source).unwrap();
    let png = copy.with_extension("png");
    image::RgbaImage::from_fn(80, 40, |x, _| {
        image::Rgba([255, 0, 0, if x < 40 { 255 } else { 0 }])
    })
    .save(&png)
    .unwrap();
    let pic = Picture::open(&png).unwrap();
    let place = |change| Edit {
        page: 0,
        rotation: 0,
        change,
    };
    pdf.revise(&[place(Change::Picture([0.1, 0.4], pic))])
        .unwrap();
    for (i, width) in [144., 72., 144.].into_iter().enumerate() {
        if i > 0 {
            pdf.revise(&[place(Change::PlacePicture(0, [0.45, 0.45], width))])
                .unwrap();
        }
        let path = copy.with_extension(format!("picture{i}.pdf"));
        pdf.save_copy(&path).unwrap();
        let r = pdf
            .render(&Request {
                path,
                ..req.clone()
            })
            .unwrap();
        assert_eq!(r.marks[0].kind, Kind::Picture);
        let [l, t, u, b] = r.marks[0].bounds;
        assert!(((u - l) * 480. - width).abs() < 0.1 && ((b - t) * 680. - width * 0.5).abs() < 0.1);
        let red = r
            .rgba
            .chunks_exact(4)
            .filter(|p| p[0] > 230 && p[1] < 20 && p[2] < 20)
            .count();
        assert!(
            (red as f32 - width * width / 4.).abs() < width * 2.,
            "{red}"
        );
        let pixel = (((t * 680. + 5.) as usize) * 480 + (u * 480. - 5.) as usize) * 4;
        assert_eq!(&r.rgba[pixel..pixel + 3], &clean.rgba[pixel..pixel + 3]);
    }
    pdf.open(&source).unwrap();
    assert!(
        pdf.render(&Request {
            path: source,
            ..req
        })
        .unwrap()
        .marks
        .is_empty()
    );
}
