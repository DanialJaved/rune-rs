//! No window, tab or graphics context is needed to read a document.
use libloading::Library;
use std::{
    ffi::{CString, c_void},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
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
    pub count: i32,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}
type Reply = Result<Raster, &'static str>;

// One pending request and one completed frame. Resizes replace queued work.
type Slot<T> = Arc<Mutex<Option<T>>>;
pub struct Reader {
    pending: Slot<Request>,
    ready: Slot<(Request, Reply)>,
    wake: mpsc::SyncSender<()>,
}
impl Reader {
    pub fn start(repaint: impl Fn() + Send + 'static) -> Self {
        let (wake, rx) = mpsc::sync_channel(1);
        let pending: Slot<Request> = Default::default();
        let ready: Slot<(Request, Reply)> = Default::default();
        let (input, output) = (pending.clone(), ready.clone());
        std::thread::spawn(move || {
            let mut pdf = None;
            while rx.recv().is_ok() {
                let Some(req) = input.lock().unwrap().take() else {
                    continue;
                };
                let result = (|| {
                    if pdf.is_none() {
                        pdf = Some(Pdf::new()?);
                    }
                    pdf.as_mut().unwrap().render(&req)
                })();
                *output.lock().unwrap() = Some((req, result));
                repaint();
            }
        });
        Self {
            pending,
            ready,
            wake,
        }
    }
    pub fn request(&self, req: Request) {
        *self.pending.lock().unwrap() = Some(req);
        let _ = self.wake.try_send(());
    }
    pub fn poll(&self) -> Option<(Request, Reply)> {
        self.ready.lock().unwrap().take()
    }
}

type Handle = *mut c_void;
struct Pdf {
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
impl Pdf {
    fn new() -> Result<Self, &'static str> {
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
                lib,
                path: PathBuf::new(),
                doc: std::ptr::null_mut(),
            })
        }
    }
    fn render(&mut self, req: &Request) -> Reply {
        // SAFETY: resolve symbols before acquiring pages. The bitmap borrows the
        // fixed-size Vec until destroyed. No pointers leave this worker.
        unsafe {
            let lib = &self.lib;
            let load = api!(
                lib,
                FPDF_LoadDocument,
                unsafe extern "C" fn(*const i8, *const i8) -> Handle
            );
            let close = api!(lib, FPDF_CloseDocument, unsafe extern "C" fn(Handle));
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
            if self.path != req.path {
                let name = CString::new(req.path.to_str().ok_or("Invalid path")?)
                    .map_err(|_| "Invalid path")?;
                let doc = load(name.as_ptr(), std::ptr::null());
                if doc.is_null() {
                    return Err("Cannot open this PDF. Check the file or its password.");
                }
                if !self.doc.is_null() {
                    close(self.doc)
                }
                self.doc = doc;
                self.path = req.path.clone();
            }
            if self.doc.is_null() {
                return Err("No document");
            }
            let count = count(self.doc);
            if !(0..count).contains(&req.page) {
                return Err("Page unavailable");
            }
            let p = page(self.doc, req.page);
            if p.is_null() {
                return Err("Could not load page");
            }
            let (w, h) = (width(p), height(p));
            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                release(p);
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
                release(p);
                return Err("Could not allocate page");
            }
            render(b, p, 0, 0, w, h, req.rotation, 0x11); // annotations + reverse byte order
            destroy(b);
            release(p);
            Ok(Raster {
                count,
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
    let mut req = Request {
        path: PathBuf::from("../tests/corpus/book-1000.pdf"),
        page: 999,
        bounds: [600, 800],
        rotation: 0,
        thumbnail: false,
    };
    let raster = pdf.render(&req).unwrap();
    assert_eq!(raster.count, 1000);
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
