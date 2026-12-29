//! Shared widgets stay loaded together during edits. No JavaScript, URI, submit or action callbacks.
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
    appearance: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Text(String),
    Styled(String, u8, [u8; 3]),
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
    siblings: Vec<(i32, Owned)>,
}
unsafe extern "C" fn resolve(info: *const Info, _: Handle, index: i32) -> Handle {
    unsafe {
        if index == (*info).index {
            (*info).page
        } else {
            (&(*info).siblings)
                .iter()
                .find(|(i, _)| *i == index)
                .map_or(std::ptr::null_mut(), |(_, p)| p.0)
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
            for (_, p) in &self.info.siblings {
                (self.before)(p.0, self.handle);
            }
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
                siblings: vec![],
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
    pub(super) fn fill_group(
        &self,
        doc: Handle,
        page: Handle,
        edit: &Edit,
        changed: &mut std::collections::BTreeSet<i32>,
    ) -> ResultOf<()> {
        let Change::Fill(index, name, value) = &edit.change else {
            unreachable!()
        };
        let lib = &self.lib;
        let mut form = self
            .form(doc, page, edit.page)?
            .ok_or("No interactive form.")?;
        let controls = unsafe {
            api!(lib, FPDFAnnot_GetFormControlCount, Query)(form.handle, form.annot(*index)?.0)
        };
        if controls < 1 {
            return Err("Cannot verify field group.");
        }
        if controls > 1 {
            // PDFium regenerates text appearances only for loaded page views.
            let mut remaining =
                controls - form.fields(0)?.iter().filter(|a| a.name == *name).count() as i32;
            let count =
                unsafe { api!(lib, FPDF_GetPageCount, unsafe extern "C" fn(Handle) -> i32)(doc) };
            let after = unsafe {
                api!(
                    lib,
                    FORM_OnAfterLoadPage,
                    unsafe extern "C" fn(Handle, Handle)
                )
            };
            for n in 0..count {
                if remaining <= 0 {
                    break;
                }
                if n == edit.page {
                    continue;
                }
                let p = self.page_handle(doc, n)?;
                let mut found = false;
                unsafe {
                    let len = api!(
                        lib,
                        FPDFPage_GetAnnotCount,
                        unsafe extern "C" fn(Handle) -> i32
                    )(p.0);
                    let read = api!(
                        lib,
                        FPDFAnnot_GetFormFieldName,
                        unsafe extern "C" fn(Handle, Handle, *mut u16, u32) -> u32
                    );
                    for i in 0..len {
                        let a = form.page_annot(p.0, i)?;
                        if api!(
                            lib,
                            FPDFAnnot_GetSubtype,
                            unsafe extern "C" fn(Handle) -> i32
                        )(a.0)
                            == 20
                            && wide(|b, l| read(form.handle, a.0, b, l))? == *name
                        {
                            found = true;
                            remaining -= 1;
                        }
                    }
                }
                if found {
                    if form.info.siblings.len() >= 127 {
                        return Err("Field spans more than 128 pages.");
                    }
                    changed.insert(n);
                    let handle = p.0;
                    form.info.siblings.push((n, p));
                    unsafe {
                        after(handle, form.handle);
                    }
                }
            }
            if remaining != 0 {
                return Err("Cannot locate all field widgets.");
            }
        }
        form.fill(*index, name, value)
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
impl Field {
    // Change only a simple, explicit default appearance. Keep the document's
    // own font reference and leave inherited or compound operators alone.
    fn parsed(&self) -> Option<(&str, u8, [u8; 3])> {
        let tokens: Vec<_> = self.appearance.split_ascii_whitespace().collect();
        let (font, size, colour) = match tokens.as_slice() {
            [font, size, "Tf", gray, "g"] => (*font, *size, [*gray; 3]),
            [font, size, "Tf", r, g, b, "rg"] => (*font, *size, [*r, *g, *b]),
            _ => return None,
        };
        let resource = font.strip_prefix('/')?;
        if resource.is_empty()
            || !resource
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
            || !size.parse::<f32>().ok()?.is_finite()
            || colour
                .iter()
                .any(|c| !c.parse::<f32>().is_ok_and(|v| (0.0..=1.0).contains(&v)))
        {
            return None;
        }
        let size = size.parse::<f32>().ok()?;
        if size != 0. && (!(6.0..=72.0).contains(&size) || size.fract() != 0.) {
            return None;
        }
        Some((
            font,
            size as u8,
            colour.map(|s| (s.parse::<f32>().unwrap() * 255.).round() as u8),
        ))
    }
    pub fn style(&self) -> Option<(u8, [u8; 3])> {
        if self.kind != 6 || self.locked {
            return None;
        }
        self.parsed().map(|(_, size, rgb)| (size, rgb))
    }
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
        self.page_annot(self.info.page, i)
    }
    fn page_annot(&self, page: Handle, i: i32) -> ResultOf<Owned> {
        unsafe {
            let close = api!(self.lib, FPDFPage_CloseAnnot, unsafe extern "C" fn(Handle));
            let a = api!(
                self.lib,
                FPDFPage_GetAnnot,
                unsafe extern "C" fn(Handle, i32) -> Handle
            )(page, i);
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
                let read = api!(
                    lib,
                    FPDFAnnot_GetStringValue,
                    unsafe extern "C" fn(Handle, *const i8, *mut u16, u32) -> u32
                );
                let appearance = if kind == 6 {
                    wide(|b, n| read(a, c"DA".as_ptr(), b, n))?
                } else {
                    String::new()
                };
                budget = budget
                    .checked_sub(name.len() + value.len() + appearance.len() + 128)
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
                    appearance,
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
        if let Fill::Styled(text, size, rgb) = fill {
            if field.style().is_none() || (*size != 0 && !(6..=72).contains(size)) {
                return Err("Field formatting unavailable.");
            }
            let [r, g, b] = rgb.map(|c| c as f32 / 255.);
            let da = format!(
                "{} {size} Tf {r:.4} {g:.4} {b:.4} rg",
                field.parsed().unwrap().0
            );
            let buf: Vec<_> = da.encode_utf16().chain([0]).collect();
            unsafe {
                let write = api!(
                    lib,
                    FPDFAnnot_SetStringValue,
                    unsafe extern "C" fn(Handle, *const i8, *const u16) -> i32
                );
                if write(a.0, c"DA".as_ptr(), buf.as_ptr()) == 0 || get()?.appearance != da {
                    return Err("Cannot verify field formatting.");
                }
            }
            // Commit a fresh appearance stream even on a style-only edit.
            if !field.value.is_empty() {
                self.fill(index, name, &Fill::Text(String::new()))?;
            }
            return self.fill(index, name, &Fill::Text(text.clone()));
        }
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
            Fill::Styled(..) => unreachable!(),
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
    edits.push(Edit {
        page: 0,
        rotation: 0,
        change: Change::Fill(
            0,
            "name".into(),
            Fill::Styled("Ada".into(), 18, [20, 60, 200]),
        ),
    });
    pdf.revise(&edits).unwrap();
    let styled = pdf.render(&req).unwrap();
    let blue = |r: &Raster| {
        r.rgba
            .chunks_exact(4)
            .filter(|c| c[2] > 150 && c[0] < 90)
            .count()
    };
    assert!(blue(&styled) > blue(&after) + 30);
    assert_eq!(styled.fields[0].style(), Some((18, [20, 60, 200])));
    let mut inherited = styled.fields[0].clone();
    inherited.appearance.clear();
    assert!(inherited.style().is_none());
    inherited.appearance = "/Helv 10 Tf 0 g q".into();
    assert!(inherited.style().is_none());
    let after = styled;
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
    // Page import can drop the AcroForm dictionary. Never publish that loss.
    let extracted = req.path.with_extension("pages.pdf");
    let error = pdf.write_pdf(&extracted, Some(&[0])).unwrap_err();
    assert!(
        error.contains("appearance") || error.contains("form verification"),
        "{error}"
    );
    assert!(!extracted.exists());
    edits.pop();
    edits.push(Edit {
        page: 1,
        rotation: 0,
        change: Change::Blank(-1, [612., 792.]),
    });
    pdf.revise(&edits).unwrap();
    pdf.save_copy(&req.path).unwrap();
    assert!(pdf.save_copy(&req.path).is_err());
    let saved = pdf.render(&req).unwrap();
    assert_eq!(saved.fields, after.fields);
    assert!(saved.rgba == after.rgba);
    assert_eq!(bytes, std::fs::read(source).unwrap());
    shared_widgets(pdf, req.path.with_extension("shared.pdf"));
}

#[cfg(test)]
fn shared_widgets(pdf: &mut Pdf, dest: PathBuf) {
    let source = PathBuf::from("fixtures/SharedFields.pdf");
    let bytes = std::fs::read(&source).unwrap();
    let read = |pdf: &mut Pdf, path: &PathBuf| {
        [0, 1].map(|page| {
            pdf.render(&Request {
                path: path.clone(),
                page,
                bounds: [300, 300],
                rotation: 0,
                thumbnail: false,
            })
            .unwrap()
        })
    };
    let before = read(pdf, &source);
    assert!(before[0].fields[0].checked && !before[1].fields[0].checked);
    assert_eq!(before[0].fields[2].choice, Some(0));
    let edits = [
        (1, 0, "plan", Fill::Check(true)),
        (1, 1, "shared", Fill::Text("Saffron".into())),
        (0, 2, "city", Fill::Choice(2)),
    ]
    .map(|(page, i, name, value)| Edit {
        page,
        rotation: 0,
        change: Change::Fill(i, name.into(), value),
    });
    pdf.revise(&edits[..2]).unwrap();
    let after = read(pdf, &source);
    assert!(!after[0].fields[0].checked && after[1].fields[0].checked);
    fn rows(r: &Raster, a: usize, b: usize) -> &[u8] {
        &r.rgba[a * 1200..b * 1200]
    }
    for i in 0..2 {
        assert_eq!(after[i].fields[1].value, "Saffron");
        assert!(
            rows(&before[i], 30, 50) != rows(&after[i], 30, 50),
            "radio {i}"
        );
        assert!(
            rows(&before[i], 90, 120) != rows(&after[i], 90, 120),
            "text {i}"
        );
    }
    assert!(rows(&after[0], 90, 120) == rows(&after[1], 90, 120));
    assert_eq!(pdf.changed.iter().copied().collect::<Vec<_>>(), [0, 1]);
    pdf.revise(&[]).unwrap();
    let undone = read(pdf, &source);
    for i in 0..2 {
        assert!(undone[i].rgba == before[i].rgba);
    }
    pdf.revise(&edits).unwrap();
    let expected = read(pdf, &source);
    assert_eq!(expected[0].fields[2].choice, Some(2));
    assert_eq!(expected[0].fields[2].value, "KHI");
    assert!(rows(&before[0], 150, 260) != rows(&expected[0], 150, 260));
    pdf.save_copy(&dest).unwrap();
    let saved = read(pdf, &dest);
    for i in 0..2 {
        assert_eq!(expected[i].fields, saved[i].fields);
        assert!(expected[i].rgba == saved[i].rgba);
    }
    assert_eq!(bytes, std::fs::read(source).unwrap());
}
