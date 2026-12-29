//! No window, tab or graphics context is needed to read a document.
use libloading::Library;
use std::{
    ffi::{CString, c_void},
    path::PathBuf,
    sync::mpsc,
};

#[derive(Clone, PartialEq, Debug)]
pub struct Request {
    pub path: PathBuf,
    pub page: i32,
    pub bounds: [u32; 2],
    pub rotation: i32,
    pub thumbnail: bool,
}

pub struct Raster {
    pub fields: Vec<Field>,
    pub links: Vec<Link>,
    pub marks: Vec<Mark>,
    pub letters: Vec<Letter>,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Info {
    pub sizes: Vec<[f32; 2]>,
    pub chapters: Vec<Chapter>,
}
pub struct Chapter {
    pub title: String,
    pub depth: usize,
    pub page: Option<i32>,
}
pub struct Letter {
    pub value: char,
    pub bounds: [f32; 4],
}
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub excerpt: String,
    pub emphasis: std::ops::Range<usize>,
    pub page: i32,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Copy, PartialEq)]
pub struct FieldScan {
    pub page: i32,
    pub step: i32,
    pub count: i32,
    pub remaining: i32,
    pub rotation: i32,
}
pub enum Job {
    Scan(FieldScan),
    Preview(PathBuf),
    Properties,
    Export(Export),
    Revise(Vec<Edit>),
    Save(PathBuf, Option<Vec<i32>>),
    Open(PathBuf),
    Render(Request),
    Find {
        query: String,
        case_sensitive: bool,
        start: i32,
        end: i32,
    },
}
pub enum Output {
    Scanned(FieldScan, FieldScan, Option<Field>),
    Preview(PathBuf, Option<Raster>),
    Properties(Result<Properties, &'static str>),
    Exported(Export, Result<[usize; 2], &'static str>),
    Revised(Result<(), &'static str>),
    Saved(PathBuf, Result<(), &'static str>),
    Opened(Info),
    Painted(Request, Result<Raster, &'static str>),
    Found {
        query: String,
        case_sensitive: bool,
        start: i32,
        next: i32,
        hits: Vec<Hit>,
        has_text: bool,
        skipped: bool,
    },
}
type Reply = Result<Output, &'static str>;

// The shell submits one job at a time. Between search batches visible pages
// take priority, and obsolete scroll positions never accumulate in a queue.
pub struct Reader {
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Reply>,
    busy: bool,
}
impl Reader {
    pub fn start(repaint: impl Fn() + Send + 'static) -> Self {
        let (tx, jobs) = mpsc::channel();
        let (done, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut pdf = Pdf::new();
            while let Ok(job) = jobs.recv() {
                let result = match &mut pdf {
                    Ok(engine) => engine.run(job),
                    Err(e) => Err(*e),
                };
                if done.send(result).is_err() {
                    break;
                }
                repaint();
            }
        });
        Self {
            tx,
            rx,
            busy: false,
        }
    }
    pub fn request(&mut self, job: Job) {
        assert!(!self.busy);
        self.busy = self.tx.send(job).is_ok();
    }
    pub fn idle(&self) -> bool {
        !self.busy
    }
    pub fn poll(&mut self) -> Option<Reply> {
        let out = self.rx.try_recv().ok()?;
        self.busy = false;
        Some(out)
    }
}
type Handle = *mut c_void;
struct Pdf {
    reordered: bool,
    original: Option<(u64, std::time::SystemTime)>,
    changed: std::collections::BTreeSet<i32>,
    lib: Library,
    path: PathBuf,
    doc: Handle,
}
// Only the worker owns the library and all handles. Bind the C ABI for Win64.
macro_rules! api {
    ($lib:expr,$name:ident,$ty:ty) => {
        *$lib
            .get::<$ty>(stringify!($name).as_bytes())
            .map_err(|_| "Incompatible PDFium DLL")?
    };
}
mod annotations;
mod forms;
pub use forms::{Field, Fill};
mod picture;
mod text;
pub use picture::Picture;
pub use text::BoxStyle;
mod export;
mod links;
mod properties;
pub use annotations::{Change, Edit, Kind, Mark, Paint};
pub use export::Export;
pub use links::{Destination, Link};
pub use properties::Properties;
impl Pdf {
    fn new() -> Result<Self, &'static str> {
        #[cfg(not(debug_assertions))]
        let path = std::env::current_exe()
            .map_err(|_| "Cannot locate Rune.")?
            .with_file_name("pdfium.dll");
        #[cfg(debug_assertions)]
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("pdfium.dll");
        // SAFETY: load the project's local PDFium build by absolute path only.
        unsafe {
            let lib = Library::new(path).map_err(|_| "PDFium could not be loaded")?;
            let init = api!(lib, FPDF_InitLibrary, unsafe extern "C" fn());
            init();
            Ok(Self {
                reordered: false,
                original: None,
                changed: Default::default(),
                lib,
                path: PathBuf::new(),
                doc: std::ptr::null_mut(),
            })
        }
    }

    fn run(&mut self, job: Job) -> Reply {
        match job {
            Job::Preview(path) => {
                let image = self.preview(&path).ok();
                Ok(Output::Preview(path, image))
            }
            Job::Scan(start) => {
                let mut scan = start;
                for _ in 0..scan.remaining.min(8) {
                    scan.page = (scan.page + scan.step).rem_euclid(scan.count);
                    scan.remaining -= 1;
                    let Ok(page) = self.page_handle(self.doc, scan.page) else {
                        continue;
                    };
                    let Ok(Some(form)) = self.form(self.doc, page.0, scan.page) else {
                        continue;
                    };
                    let Ok(fields) = form.fields(scan.rotation) else {
                        continue;
                    };
                    let mut editable = fields.into_iter().filter(|f| !f.locked);
                    let field = if scan.step < 0 {
                        editable.next_back()
                    } else {
                        editable.next()
                    };
                    if field.is_some() {
                        return Ok(Output::Scanned(start, scan, field));
                    }
                }
                Ok(Output::Scanned(start, scan, None))
            }
            Job::Properties => Ok(Output::Properties(self.properties())),
            Job::Export(export) => {
                let result = self.export_png(&export);
                Ok(Output::Exported(export, result))
            }
            Job::Revise(edits) => Ok(Output::Revised(self.revise(&edits))),
            Job::Save(path, pages) => {
                let r = self.write_pdf(&path, pages.as_deref());
                Ok(Output::Saved(path, r))
            }
            Job::Open(path) => self.open(&path).map(Output::Opened),
            Job::Render(req) => {
                let r = self.render(&req);
                Ok(Output::Painted(req, r))
            }
            Job::Find {
                query,
                case_sensitive,
                start,
                end,
            } => {
                let mut hits = Vec::new();
                let mut has_text = false;
                let mut skipped = false;
                for page in start..end {
                    let Some(letters) = self.page_text(page) else {
                        skipped = true;
                        continue;
                    };
                    has_text |= letters.iter().any(|c| !c.value.is_whitespace());
                    hits.extend(matches(page, &letters, &query, case_sensitive));
                }
                Ok(Output::Found {
                    query,
                    case_sensitive,
                    start,
                    next: end,
                    hits,
                    has_text,
                    skipped,
                })
            }
        }
    }
    fn open(&mut self, path: &std::path::Path) -> Result<Info, &'static str> {
        // PDFium owns the document. Only page dimensions and outline labels are
        // retained here. Page handles, pixels and text are loaded on demand.
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDF_LoadDocument,
                unsafe extern "C" fn(*const i8, *const i8) -> Handle
            );
            let close = api!(lib, FPDF_CloseDocument, unsafe extern "C" fn(Handle));
            let count = api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32);
            let size = api!(
                lib,
                FPDF_GetPageSizeByIndexF,
                unsafe extern "C" fn(Handle, i32, *mut f32) -> i32
            );
            let name =
                CString::new(path.to_str().ok_or("Invalid path")?).map_err(|_| "Invalid path")?;
            let doc = load(name.as_ptr(), std::ptr::null());
            if doc.is_null() {
                return Err("Cannot open this PDF. Check the file or its password.");
            }
            if !self.doc.is_null() {
                close(self.doc)
            }
            self.doc = doc;
            self.path = path.into();
            self.original = annotations::stamp(path);
            self.changed.clear();
            self.reordered = false;
            let n = count(doc);
            if n <= 0 {
                return Err("No pages in this PDF");
            }
            let mut sizes = Vec::new();
            for i in 0..n {
                let mut wh = [0f32; 2];
                if size(doc, i, wh.as_mut_ptr()) == 0
                    || !wh.iter().all(|v| v.is_finite() && *v > 0.)
                {
                    wh = [612., 792.];
                }
                sizes.push(wh);
            }
            Ok(Info {
                sizes,
                chapters: self.outline(n).unwrap_or_default(),
            })
        }
    }
    fn outline(&self, count: i32) -> Result<Vec<Chapter>, &'static str> {
        // Bookmark handles are borrowed from the document. Follow local page
        // destinations only, never executing arbitrary PDF actions.
        unsafe {
            let lib = &self.lib;
            let first = api!(
                lib,
                FPDFBookmark_GetFirstChild,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let next = api!(
                lib,
                FPDFBookmark_GetNextSibling,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let title = api!(
                lib,
                FPDFBookmark_GetTitle,
                unsafe extern "C" fn(Handle, *mut u16, u32) -> u32
            );
            let dest = api!(
                lib,
                FPDFBookmark_GetDest,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let action = api!(
                lib,
                FPDFBookmark_GetAction,
                unsafe extern "C" fn(Handle) -> Handle
            );
            let kind = api!(lib, FPDFAction_GetType, unsafe extern "C" fn(Handle) -> u32);
            let target = api!(
                lib,
                FPDFAction_GetDest,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let page = api!(
                lib,
                FPDFDest_GetDestPageIndex,
                unsafe extern "C" fn(Handle, Handle) -> i32
            );
            let doc = self.doc;
            let mut todo = vec![(first(doc, std::ptr::null_mut()), 0)];
            let mut seen = std::collections::HashSet::new();
            let mut chapters = vec![];
            while let Some((b, depth)) = todo.pop() {
                if b.is_null() || !seen.insert(b) {
                    continue;
                }
                if seen.len() > 50000 {
                    break;
                }
                todo.push((next(doc, b), depth));
                todo.push((first(doc, b), depth + 1));
                let len = title(b, std::ptr::null_mut(), 0);
                if !(2..=65536).contains(&len) {
                    continue;
                }
                let mut label = vec![0u16; len as usize / 2];
                title(b, label.as_mut_ptr(), len & !1);
                let mut d = dest(doc, b);
                if d.is_null() {
                    let a = action(b);
                    if !a.is_null() && kind(a) == 1 {
                        d = target(doc, a);
                    }
                }
                let n = if d.is_null() { -1 } else { page(doc, d) };
                chapters.push(Chapter {
                    title: String::from_utf16_lossy(&label)
                        .trim_end_matches('\0')
                        .to_owned(),
                    depth,
                    page: (0..count).contains(&n).then_some(n),
                });
            }
            Ok(chapters)
        }
    }

    fn page_text(&self, n: i32) -> Option<Vec<Letter>> {
        unsafe {
            let load = self
                .lib
                .get::<unsafe extern "C" fn(Handle, i32) -> Handle>(b"FPDF_LoadPage")
                .ok()?;
            let close = self
                .lib
                .get::<unsafe extern "C" fn(Handle)>(b"FPDF_ClosePage")
                .ok()?;
            let page = load(self.doc, n);
            if page.is_null() {
                return None;
            }
            let result = self.letters(page, None);
            close(page);
            result.ok()
        }
    }
    fn letters(&self, page: Handle, rotation: Option<i32>) -> Result<Vec<Letter>, &'static str> {
        // Use PDFium's own transform for crop boxes and intrinsic page rotation.
        // Normalized coordinates keep text aligned during zoom and DPI changes.
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDFText_LoadPage,
                unsafe extern "C" fn(Handle) -> Handle
            );
            let release = api!(lib, FPDFText_ClosePage, unsafe extern "C" fn(Handle));
            let count = api!(
                lib,
                FPDFText_CountChars,
                unsafe extern "C" fn(Handle) -> i32
            );
            let unicode = api!(
                lib,
                FPDFText_GetUnicode,
                unsafe extern "C" fn(Handle, i32) -> u32
            );
            let rect = api!(
                lib,
                FPDFText_GetCharBox,
                unsafe extern "C" fn(Handle, i32, *mut f64, *mut f64, *mut f64, *mut f64) -> i32
            );
            let device = api!(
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
            let text = load(page);
            if text.is_null() {
                return Err("Text unavailable");
            }
            let mut letters = Vec::new();
            for n in 0..count(text) {
                let value = char::from_u32(unicode(text, n))
                    .filter(|&c| c != '\0')
                    .unwrap_or(' ');
                let mut bounds = [0.; 4];
                if let Some(rot) = rotation {
                    let (mut l, mut r, mut b, mut t) = (0., 0., 0., 0.);
                    if rect(text, n, &mut l, &mut r, &mut b, &mut t) != 0 {
                        let convert = |x, y| {
                            let (mut a, mut b) = (0, 0);
                            device(page, 0, 0, 100000, 100000, rot, x, y, &mut a, &mut b);
                            (a as f32 / 100000., b as f32 / 100000.)
                        };
                        let (x, y) = convert(l, t);
                        let (u, v) = convert(r, b);
                        bounds = [x.min(u), y.min(v), x.max(u), y.max(v)];
                    }
                }
                letters.push(Letter { value, bounds });
            }
            release(text);
            Ok(letters)
        }
    }
    fn render(&mut self, req: &Request) -> Result<Raster, &'static str> {
        if self.path != req.path {
            self.open(&req.path)?;
        }
        self.render_doc(self.doc, req)
    }

    // Never switch the working document, enumerate its outline or leave a
    // file handle open just because a recent card scrolled into view.
    fn preview(&self, path: &std::path::Path) -> Result<Raster, &'static str> {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
        };
        if !matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
        {
            return Err("Not a drive path");
        }
        let meta = path.metadata().map_err(|_| "Unavailable")?;
        if !meta.is_file()
            || meta.file_attributes()
                & (FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN)
                != 0
        {
            return Err("Unavailable");
        }
        let name =
            CString::new(path.to_str().ok_or("Invalid path")?).map_err(|_| "Invalid path")?;
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDF_LoadDocument,
                unsafe extern "C" fn(*const i8, *const i8) -> Handle
            );
            let close = api!(lib, FPDF_CloseDocument, unsafe extern "C" fn(Handle));
            let doc = load(name.as_ptr(), std::ptr::null());
            if doc.is_null() {
                return Err("Unavailable");
            }
            let raster = self.render_doc(
                doc,
                &Request {
                    path: path.to_owned(),
                    page: 0,
                    bounds: [320, 264],
                    rotation: 0,
                    thumbnail: true,
                },
            );
            close(doc);
            raster
        }
    }

    fn render_doc(&self, doc: Handle, req: &Request) -> Result<Raster, &'static str> {
        unsafe {
            let lib = &self.lib;
            let count = api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32);
            let page = api!(
                lib,
                FPDF_LoadPage,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let release = api!(lib, FPDF_ClosePage, unsafe extern "C" fn(Handle));
            let width = api!(lib, FPDF_GetPageWidthF, unsafe extern "C" fn(Handle) -> f32);
            let height = api!(
                lib,
                FPDF_GetPageHeightF,
                unsafe extern "C" fn(Handle) -> f32
            );
            let bitmap = api!(
                lib,
                FPDFBitmap_CreateEx,
                unsafe extern "C" fn(i32, i32, i32, Handle, i32) -> Handle
            );
            let destroy = api!(lib, FPDFBitmap_Destroy, unsafe extern "C" fn(Handle));
            let render = api!(
                lib,
                FPDF_RenderPageBitmap,
                unsafe extern "C" fn(Handle, Handle, i32, i32, i32, i32, i32, i32)
            );
            if doc.is_null() {
                return Err("No document");
            }
            let count = count(doc);
            if !(0..count).contains(&req.page) {
                return Err("Page unavailable");
            }
            let p = page(doc, req.page);
            if p.is_null() {
                return Err("Could not load page");
            }
            let _page = annotations::Owned(p, release);
            let form = self.form(doc, p, req.page)?;
            let (w, h) = (width(p), height(p));
            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                return Err("Invalid page size");
            }
            let (w, h) = if req.rotation % 2 == 1 {
                (h, w)
            } else {
                (w, h)
            };
            let scale =
                (req.bounds[0].min(4096) as f32 / w).min(req.bounds[1].min(4096) as f32 / h);
            let (w, h) = (
                (w * scale).round().clamp(1., 4096.) as i32,
                (h * scale).round().clamp(1., 4096.) as i32,
            );
            let mut rgba = vec![255; (w * h * 4) as usize];
            let b = bitmap(w, h, 4, rgba.as_mut_ptr().cast(), w * 4);
            if b.is_null() {
                return Err("Could not allocate page");
            }
            render(b, p, 0, 0, w, h, req.rotation, 0x11); // annotations + reverse byte order
            let bitmap_guard = annotations::Owned(b, destroy);
            let mut fields = vec![];
            if let Some(form) = form {
                form.draw(b, w, h, req.rotation)?;
                if !req.thumbnail {
                    fields = form.fields(req.rotation).unwrap_or_default();
                }
            }
            drop(bitmap_guard);
            let links = if req.thumbnail {
                Vec::new()
            } else {
                self.links(p, req.rotation, count).unwrap_or_default()
            };
            let letters = if req.thumbnail {
                vec![]
            } else {
                self.letters(p, Some(req.rotation)).unwrap_or_default()
            };
            let marks = if req.thumbnail {
                vec![]
            } else {
                self.marks(p, req.rotation).unwrap_or_default()
            };

            Ok(Raster {
                fields,
                links,
                marks,
                letters,
                size: [w as usize, h as usize],
                rgba,
            })
        }
    }
}
impl Drop for Pdf {
    fn drop(&mut self) {
        unsafe {
            if !self.doc.is_null()
                && let Ok(close) = self
                    .lib
                    .get::<unsafe extern "C" fn(Handle)>(b"FPDF_CloseDocument")
            {
                close(self.doc)
            }
            if let Ok(end) = self
                .lib
                .get::<unsafe extern "C" fn()>(b"FPDF_DestroyLibrary")
            {
                end()
            }
        }
    }
}

#[test]
fn corpus() {
    let mut pdf = Pdf::new().unwrap();
    let info = pdf
        .open(std::path::Path::new("fixtures/Coastal Notes.pdf"))
        .unwrap();
    assert_eq!(
        info.sizes,
        [[480., 680.], [760., 380.], [500., 500.], [480., 680.]]
    );
    annotations::round_trip(&mut pdf);
    let props = pdf.properties().unwrap();
    assert!(!props.fonts.is_empty());
    assert!(
        props
            .details
            .iter()
            .any(|(name, value)| *name == "Producer" && value.contains("ReportLab"))
    );
    let mut export = Export {
        page: 0,
        rotation: 0,
        long_edge: 1024,
        path: pdf.path.clone(),
    };
    assert!(pdf.export_png(&export).is_err());
    export.path = PathBuf::from("target/unused.jpg");
    assert!(pdf.export_png(&export).is_err());
    assert_eq!(info.chapters.len(), 4);
    assert_eq!(info.chapters[1].title, "Salt marshes");
    assert_eq!(info.chapters[1].page, Some(1));
    assert_eq!(info.chapters[1].depth, 1);
    let active = pdf.doc;
    let cover = pdf
        .preview(&std::path::absolute("fixtures/NoText.pdf").unwrap())
        .unwrap();
    assert!(cover.size[0] <= 320 && cover.size[1] <= 264);
    assert!(
        pdf.preview(&std::path::absolute("fixtures/missing.pdf").unwrap())
            .is_err()
    );
    assert_eq!(pdf.doc, active);
    for page in 0..4 {
        let text = pdf.page_text(page).unwrap();
        assert_eq!(matches(page, &text, "TIDE", false).len(), 1);
        assert!(matches(page, &text, "TIDE", true).is_empty());
    }
    pdf.open(std::path::Path::new("../tests/corpus/form.pdf"))
        .unwrap();
    assert!(
        pdf.properties()
            .unwrap()
            .details
            .iter()
            .any(|(label, value)| *label == "Form" && value == "AcroForm")
    );
    forms::round_trip(&mut pdf);
    pdf.open(std::path::Path::new("fixtures/NoText.pdf"))
        .unwrap();
    assert!(pdf.page_text(0).unwrap().is_empty());
    let mut req = Request {
        path: PathBuf::from("../tests/corpus/book-1000.pdf"),
        page: 999,
        bounds: [600, 800],
        rotation: 0,
        thumbnail: false,
    };
    let raster = pdf.render(&req).unwrap();
    assert_eq!(pdf.open(&req.path).unwrap().sizes.len(), 1000);
    assert!(!raster.letters.is_empty());
    assert!(raster.rgba.iter().any(|&v| v < 200));
    req.thumbnail = true;
    req.bounds = [244, 218];
    let portrait = pdf.render(&req).unwrap();
    assert!(portrait.size[0] < portrait.size[1]);
    req.rotation = 1;
    let landscape = pdf.render(&req).unwrap();
    assert!(landscape.size[0] > landscape.size[1]);
    req.page = 1000;
    assert!(pdf.render(&req).is_err());
    req.path = "../tests/corpus/corrupt.pdf".into();
    req.page = 0;
    assert!(pdf.render(&req).is_err());
    req.path = "../tests/corpus/hello.pdf".into();
    assert!(pdf.render(&req).is_ok());
}

fn matches(page: i32, letters: &[Letter], query: &str, case_sensitive: bool) -> Vec<Hit> {
    if query.is_empty() {
        return vec![];
    }
    let mut text = String::new();
    let mut offsets = Vec::new();
    for (i, c) in letters.iter().enumerate() {
        if case_sensitive {
            text.push(c.value);
        } else {
            text.extend(c.value.to_lowercase());
        }
        offsets.resize(text.len(), i);
    }
    let needle = if case_sensitive {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    text.match_indices(&needle)
        .map(|(i, s)| {
            let start = offsets[i];
            let end = offsets[i + s.len() - 1] + 1;
            let mut left = start;
            while left > 0 && start - left < 18 && !matches!(letters[left - 1].value, '\n' | '\r') {
                left -= 1;
            }
            let mut right = end.min(start + 32);
            while right < letters.len()
                && right < end + 32
                && right < start + 54
                && !matches!(letters[right].value, '\n' | '\r')
            {
                right += 1;
            }
            let mut excerpt = String::new();
            if left > 0 && !letters[left - 1].value.is_whitespace() {
                excerpt.push('…');
            }
            excerpt.extend(letters[left..start].iter().map(|l| l.value));
            let from = excerpt.len();
            excerpt.extend(letters[start..end.min(right)].iter().map(|l| {
                if l.value.is_whitespace() {
                    ' '
                } else {
                    l.value
                }
            }));
            let emphasis = from..excerpt.len();
            if end < right {
                excerpt.extend(letters[end..right].iter().map(|l| l.value));
            }
            if right < letters.len() && !matches!(letters[right].value, '\n' | '\r') {
                excerpt.push('…');
            }
            Hit {
                emphasis,
                page,
                start,
                end,
                excerpt,
            }
        })
        .collect()
}
