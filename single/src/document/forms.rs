//! One live page per form environment. No JavaScript, URI, submit or action callbacks.
use super::{annotations::Owned, *};
type ResultOf<T> = Result<T, &'static str>;
type Query = unsafe extern "C" fn(Handle, Handle) -> i32;
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub index: i32,
    pub name: String,
    pub value: String,
    pub kind: i32,
    pub bounds: [f32; 4],
    pub locked: bool,
    pub checked: bool,
    pub options: Vec<String>,
    pub choice: Option<usize>,
    pub multiline: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Text(String),
    Check(bool),
    Choice(usize),
}

// FPDF_FORMFILLINFO v1 prefix followed by worker-local callback state.
// The allocation stays fixed until after ExitFormFillEnvironment.
#[repr(C)]
struct Info {
    version: i32,
    callbacks: [usize; 16],
    page: Handle,
    index: i32,
}
unsafe extern "C" fn resolve(info: *const Info, _: Handle, index: i32) -> Handle {
    unsafe {
        if index == (*info).index {
            (*info).page
        } else {
            std::ptr::null_mut()
        }
    }
}
unsafe extern "C" fn current(info: *const Info, _: Handle) -> Handle {
    unsafe { (*info).page }
}
unsafe extern "C" fn rotation(_: Handle, _: Handle) -> i32 {
    0
}
unsafe extern "C" fn invalidate(_: Handle, _: Handle, _: f64, _: f64, _: f64, _: f64) {}
pub(super) struct Form<'a> {
    lib: &'a Library,
    info: Box<Info>,
    handle: Handle,
    before: unsafe extern "C" fn(Handle, Handle),
    exit: unsafe extern "C" fn(Handle),
}
impl Drop for Form<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.before)(self.info.page, self.handle);
            (self.exit)(self.handle);
        }
    }
}
impl Pdf {
    pub(super) fn form(&self, doc: Handle, page: Handle, index: i32) -> ResultOf<Option<Form<'_>>> {
        let lib = &self.lib;
        unsafe {
            if api!(lib, FPDF_GetFormType, unsafe extern "C" fn(Handle) -> i32)(doc) != 1 {
                return Ok(None);
            }
            let mut info = Box::new(Info {
                version: 1,
                callbacks: [0; 16],
                page,
                index,
            });
            info.callbacks[1] = invalidate as *const () as usize;
            info.callbacks[8] = resolve as *const () as usize;
            info.callbacks[9] = current as *const () as usize;
            info.callbacks[10] = rotation as *const () as usize;
            let before = api!(
                lib,
                FORM_OnBeforeClosePage,
                unsafe extern "C" fn(Handle, Handle)
            );
            let after = api!(
                lib,
                FORM_OnAfterLoadPage,
                unsafe extern "C" fn(Handle, Handle)
            );
            let exit = api!(
                lib,
                FPDFDOC_ExitFormFillEnvironment,
                unsafe extern "C" fn(Handle)
            );
            let handle = api!(
                lib,
                FPDFDOC_InitFormFillEnvironment,
                unsafe extern "C" fn(Handle, *mut Info) -> Handle
            )(doc, &mut *info);
            if handle.is_null() {
                return Err("Cannot initialize PDF forms.");
            }
            after(page, handle);
            Ok(Some(Form {
                lib,
                info,
                handle,
                before,
                exit,
            }))
        }
    }
    pub(super) fn fields(&self, doc: Handle, page: Handle, index: i32) -> ResultOf<Vec<Field>> {
        match self.form(doc, page, index)? {
            Some(form) => form.fields(0),
            None => Ok(vec![]),
        }
    }
}
fn wide(read: impl Fn(*mut u16, u32) -> u32) -> ResultOf<String> {
    let n = read(std::ptr::null_mut(), 0);
    if n == 0 {
        return Ok(String::new());
    }
    if n > 65536 || n % 2 != 0 {
        return Err("Invalid form text length.");
    }
    let mut buf = vec![0; n as usize / 2];
    if read(buf.as_mut_ptr(), n) != n || buf.pop() != Some(0) {
        return Err("Cannot read form text.");
    }
    String::from_utf16(&buf).map_err(|_| "Invalid form text.")
}
impl Form<'_> {
    pub(super) fn draw(&self, b: Handle, w: i32, h: i32, rot: i32) -> ResultOf<()> {
        unsafe {
            api!(
                self.lib,
                FPDF_FFLDraw,
                unsafe extern "C" fn(Handle, Handle, Handle, i32, i32, i32, i32, i32, i32)
            )(self.handle, b, self.info.page, 0, 0, w, h, rot, 0x11);
        }
        Ok(())
    }
    fn annot(&self, i: i32) -> ResultOf<Owned> {
        unsafe {
            let close = api!(self.lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
            let a = api!(
                self.lib,
                FPDFPage_GetAnnot,
                unsafe extern "C" fn(Handle, i32) -> Handle
            )(self.info.page, i);
            if a.is_null() {
                return Err("Cannot read form widget.");
            }
            Ok(Owned(a, close))
        }
    }
    pub(super) fn fields(&self, rot: i32) -> ResultOf<Vec<Field>> {
        let (lib, f, p) = (self.lib, self.handle, self.info.page);
        unsafe {
            let count = api!(
                lib,
                FPDFPage_GetAnnotCount,
                unsafe extern "C" fn(Handle) -> i32
            )(p);
            let mut out = vec![];
            let mut budget = 4_000_000usize;
            for index in 0..count {
                let guard = self.annot(index)?;
                let a = guard.0;
                if api!(
                    lib,
                    FPDFAnnot_GetSubtype,
                    unsafe extern "C" fn(Handle) -> i32
                )(a) != 20
                {
                    continue;
                }
                let flags = api!(lib, FPDFAnnot_GetFlags, unsafe extern "C" fn(Handle) -> i32)(a);
                let ff = api!(lib, FPDFAnnot_GetFormFieldFlags, Query)(f, a);
                let kind = api!(lib, FPDFAnnot_GetFormFieldType, Query)(f, a);
                let mut r = [0f32; 4];
                if api!(
                    lib,
                    FPDFAnnot_GetRect,
                    unsafe extern "C" fn(Handle, *mut f32) -> i32
                )(a, r.as_mut_ptr())
                    == 0
                {
                    return Err("Invalid widget bounds.");
                }
                let point = |x: f32, y: f32| -> ResultOf<[f32; 2]> {
                    let (mut u, mut v) = (0, 0);
                    if api!(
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
                    )(
                        p, 0, 0, 100000, 100000, rot, x as f64, y as f64, &mut u, &mut v,
                    ) == 0
                    {
                        return Err("Invalid widget position.");
                    }
                    Ok([u as f32 / 100000., v as f32 / 100000.])
                };
                let [x, y] = point(r[0], r[1])?;
                let [u, v] = point(r[2], r[3])?;
                type Read = unsafe extern "C" fn(Handle, Handle, *mut u16, u32) -> u32;
                let name = api!(lib, FPDFAnnot_GetFormFieldName, Read);
                let value = api!(lib, FPDFAnnot_GetFormFieldValue, Read);
                let name = wide(|b, n| name(f, a, b, n))?;
                let value = wide(|b, n| value(f, a, b, n))?;
                budget = budget
                    .checked_sub(name.len() + value.len() + 128)
                    .ok_or("Form too large.")?;
                let mut options = vec![];
                let mut choice = None;
                if matches!(kind, 4 | 5) {
                    let len = api!(lib, FPDFAnnot_GetOptionCount, Query)(f, a);
                    if len > 4096 {
                        return Err("Too many form choices.");
                    }
                    let label = api!(
                        lib,
                        FPDFAnnot_GetOptionLabel,
                        unsafe extern "C" fn(Handle, Handle, i32, *mut u16, u32) -> u32
                    );
                    let selected = api!(
                        lib,
                        FPDFAnnot_IsOptionSelected,
                        unsafe extern "C" fn(Handle, Handle, i32) -> i32
                    );
                    for i in 0..len {
                        let s = wide(|b, n| label(f, a, i, b, n))?;
                        budget = budget.checked_sub(s.len() + 32).ok_or("Form too large.")?;
                        options.push(s);
                        if selected(f, a, i) != 0 {
                            choice = Some(i as usize)
                        }
                    }
                }
                let checked =
                    matches!(kind, 2 | 3) && api!(lib, FPDFAnnot_IsChecked, Query)(f, a) != 0;
                let locked = flags & (1 | 2 | 32 | 64 | 128 | 512) != 0
                    || ff & 1 != 0
                    || name.is_empty()
                    || match kind {
                        2 | 3 => false,
                        4 | 5 => options.is_empty() || ff & (1 << 21) != 0,
                        6 => ff & ((1 << 13) | (1 << 20) | (1 << 25)) != 0 || value.len() > 8000,
                        _ => true,
                    };
                out.push(Field {
                    index,
                    name,
                    value,
                    kind,
                    checked,
                    options,
                    choice,
                    locked,
                    multiline: ff & 4096 != 0,
                    bounds: [x.min(u), y.min(v), x.max(u), y.max(v)],
                });
            }
            Ok(out)
        }
    }
    pub(super) fn fill(&self, index: i32, name: &str, fill: &Fill) -> ResultOf<()> {
        let (lib, f, p) = (self.lib, self.handle, self.info.page);
        let get = || {
            self.fields(0)?
                .into_iter()
                .find(|a| a.index == index && a.name == name && !a.locked)
                .ok_or("Field unavailable or read-only.")
        };
        let field = get()?;
        let a = self.annot(index)?;
        unsafe {
            let kill = api!(
                lib,
                FORM_ForceToKillFocus,
                unsafe extern "C" fn(Handle) -> i32
            );
            let focus = api!(lib, FORM_SetFocusedAnnot, Query);
            match fill {
                Fill::Text(s)
                    if field.kind == 6
                        && s.len() <= 8000
                        && !s
                            .chars()
                            .any(|c| c.is_control() && !(field.multiline && c == '\n')) =>
                {
                    if focus(f, a.0) == 0 {
                        return Err("Cannot focus text field.");
                    }
                    api!(lib, FORM_SelectAllText, Query)(f, p);
                    let buf: Vec<_> = s.replace('\n', "\r").encode_utf16().chain([0]).collect();
                    api!(
                        lib,
                        FORM_ReplaceSelection,
                        unsafe extern "C" fn(Handle, Handle, *const u16)
                    )(f, p, buf.as_ptr());
                }
                Fill::Choice(i) if matches!(field.kind, 4 | 5) && *i < field.options.len() => {
                    if focus(f, a.0) == 0
                        || api!(
                            lib,
                            FORM_SetIndexSelected,
                            unsafe extern "C" fn(Handle, Handle, i32, i32) -> i32
                        )(f, p, *i as i32, 1)
                            == 0
                    {
                        return Err("Cannot select this option.");
                    }
                }
                Fill::Check(want) if field.kind == 2 || (field.kind == 3 && *want) => {
                    if field.checked == *want {
                        return Ok(());
                    }
                    if focus(f, a.0) == 0 {
                        return Err("Cannot focus button.");
                    }
                    api!(
                        lib,
                        FORM_OnChar,
                        unsafe extern "C" fn(Handle, Handle, i32, i32) -> i32
                    )(f, p, 32, 0);
                }
                _ => return Err("Unsupported field value."),
            }
            kill(f);
        }
        let after = get()?;
        if match fill {
            Fill::Text(s) => after.value.replace("\r\n", "\n").replace('\r', "\n") == *s,
            Fill::Choice(i) => after.choice == Some(*i),
            Fill::Check(b) => after.checked == *b,
        } {
            Ok(())
        } else {
            Err(
                "PDFium could not confirm the requested field value. Check the field length and format.",
            )
        }
    }
}

#[cfg(test)]
pub(super) fn round_trip(pdf: &mut Pdf) {
    let source = pdf.path.clone();
    let bytes = std::fs::read(&source).unwrap();
    let mut req = Request {
        path: source.clone(),
        page: 0,
        bounds: [612, 792],
        rotation: 0,
        thumbnail: false,
    };
    let before = pdf.render(&req).unwrap();
    assert_eq!(before.fields.len(), 4);
    assert!(before.fields[3].locked);
    let mut edits = vec![];
    for (i, value) in [Fill::Text("Ada".into()), Fill::Choice(2), Fill::Check(true)]
        .into_iter()
        .enumerate()
    {
        let a = &before.fields[i];
        edits.push(Edit {
            page: 0,
            rotation: 0,
            change: Change::Fill(a.index, a.name.clone(), value),
        });
        pdf.revise(&edits)
            .unwrap_or_else(|e| panic!("field {i}: {e}"));
    }
    let after = pdf.render(&req).unwrap();
    assert!(before.rgba != after.rgba);
    assert_eq!(after.fields[0].value, "Ada");
    assert_eq!(after.fields[1].value, "PK");
    assert!(after.fields[2].checked);
    for value in ["Grace", ""] {
        edits.push(Edit {
            page: 0,
            rotation: 0,
            change: Change::Fill(0, "name".into(), Fill::Text(value.into())),
        });
        pdf.revise(&edits).unwrap();
        assert_eq!(pdf.render(&req).unwrap().fields[0].value, value);
    }
    edits.truncate(3);
    pdf.revise(&edits).unwrap();
    edits.push(Edit {
        page: 0,
        rotation: 0,
        change: Change::Fill(3, "submit".into(), Fill::Check(true)),
    });
    assert!(pdf.revise(&edits).is_err());
    assert_eq!(pdf.render(&req).unwrap().fields, after.fields);
    req.path = PathBuf::from(format!(
        "target/form-{}-{}.pdf",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    pdf.save_copy(&req.path).unwrap();
    assert!(pdf.save_copy(&req.path).is_err());
    let saved = pdf.render(&req).unwrap();
    assert_eq!(saved.fields, after.fields);
    assert!(saved.rgba == after.rgba);
    assert_eq!(bytes, std::fs::read(source).unwrap());
}
