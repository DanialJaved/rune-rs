use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Properties {
    pub details: Vec<(&'static str, String)>,
    pub fonts: BTreeMap<String, String>,
    pub incomplete: bool,
    pub signatures: Vec<Vec<(&'static str, String)>>,
}

// PDFium reports metadata buffer sizes in bytes, including the terminator.
fn wide(read: impl Fn(*mut u16, u32) -> u32) -> String {
    let n = read(std::ptr::null_mut(), 0);
    if n == 0 {
        return String::new();
    }
    if n > 131072 || n % 2 != 0 {
        return "Unavailable".into();
    }
    let mut buf = vec![0u16; n as usize / 2];
    if read(buf.as_mut_ptr(), n) != n {
        return "Unavailable".into();
    }
    String::from_utf16_lossy(&buf)
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}
fn narrow(read: impl Fn(*mut u8, u32) -> u32) -> String {
    let n = read(std::ptr::null_mut(), 0);
    if n == 0 || n > 65536 {
        return String::new();
    }
    let mut buf = vec![0u8; n as usize];
    if read(buf.as_mut_ptr(), n) != n {
        return String::new();
    }
    String::from_utf8_lossy(&buf)
        .trim_end_matches('\0')
        .to_owned()
}

fn date(raw: String) -> String {
    let s = raw.strip_prefix("D:").unwrap_or(&raw);
    if s.as_bytes()
        .get(..14)
        .is_some_and(|b| b.iter().all(u8::is_ascii_digit))
    {
        let zone = match &s[14..] {
            "Z" | "+00'00'" | "-00'00'" => " UTC".to_string(),
            "" => String::new(),
            other => format!(" {}", other.trim_end_matches('\'').replace('\'', ":")),
        };
        format!(
            "{}-{}-{}  {}:{}:{}{}",
            &s[..4],
            &s[4..6],
            &s[6..8],
            &s[8..10],
            &s[10..12],
            &s[12..14],
            zone
        )
    } else {
        raw
    }
}

impl Pdf {
    pub(super) fn properties(&self) -> Result<Properties, &'static str> {
        let doc = self.doc;
        if doc.is_null() {
            return Err("No document");
        }
        let lib = &self.lib;
        let mut out = Properties::default();
        let rows = &mut out.details;
        if let Some((bytes, _)) = self.original {
            rows.push(("File size", format!("{bytes} bytes")));
        }
        unsafe {
            let meta = api!(
                lib,
                FPDF_GetMetaText,
                unsafe extern "C" fn(Handle, *const i8, *mut u16, u32) -> u32
            );
            for (label, tag) in [
                ("Title", c"Title"),
                ("Author", c"Author"),
                ("Subject", c"Subject"),
                ("Keywords", c"Keywords"),
                ("Creator", c"Creator"),
                ("Producer", c"Producer"),
                ("Created", c"CreationDate"),
                ("Modified", c"ModDate"),
            ] {
                let value = wide(|p, n| meta(doc, tag.as_ptr(), p, n));
                rows.push((
                    label,
                    if matches!(label, "Created" | "Modified") {
                        date(value)
                    } else {
                        value
                    },
                ));
            }
            let version = api!(
                lib,
                FPDF_GetFileVersion,
                unsafe extern "C" fn(Handle, *mut i32) -> i32
            );
            let mut v = 0;
            if version(doc, &mut v) != 0 {
                rows.push(("PDF version", format!("{}.{}", v / 10, v % 10)));
            }
            macro_rules! field {
                ($name:ident) => {
                    (api!(lib, $name, unsafe extern "C" fn(Handle) -> i32))(doc)
                };
            }
            let rev = field!(FPDF_GetSecurityHandlerRevision);
            rows.push((
                "Encryption",
                if rev < 0 {
                    "None".into()
                } else {
                    format!("Revision {rev}")
                },
            ));
            let permissions = (api!(
                lib,
                FPDF_GetDocPermissions,
                unsafe extern "C" fn(Handle) -> u32
            ))(doc);
            let allowed = [
                (4, "print"),
                (2048, "high-resolution print"),
                (8, "edit"),
                (16, "copy"),
                (32, "annotate"),
                (256, "fill forms"),
                (512, "accessibility"),
                (1024, "assemble"),
            ]
            .into_iter()
            .filter_map(|(bit, label)| (permissions & bit != 0).then_some(label))
            .collect::<Vec<_>>();
            rows.push((
                "Allowed",
                match allowed.len() {
                    8 => "All".into(),
                    0 => "None".into(),
                    _ => allowed.join(", "),
                },
            ));
            rows.push((
                "Tagged",
                if field!(FPDFCatalog_IsTagged) != 0 {
                    "Yes"
                } else {
                    "No"
                }
                .into(),
            ));
            rows.push((
                "Form",
                match field!(FPDF_GetFormType) {
                    0 => "None",
                    1 => "AcroForm",
                    2 | 3 => "XFA",
                    _ => "Unknown",
                }
                .into(),
            ));
            rows.push((
                "Attachments",
                field!(FPDFDoc_GetAttachmentCount).to_string(),
            ));
            let signatures = field!(FPDF_GetSignatureCount);
            rows.push(("Signatures", signatures.to_string()));
            if signatures > 0 {
                let get = api!(
                    lib,
                    FPDF_GetSignatureObject,
                    unsafe extern "C" fn(Handle, i32) -> Handle
                );
                let time = api!(
                    lib,
                    FPDFSignatureObj_GetTime,
                    unsafe extern "C" fn(Handle, *mut u8, u32) -> u32
                );
                let reason = api!(
                    lib,
                    FPDFSignatureObj_GetReason,
                    unsafe extern "C" fn(Handle, *mut u16, u32) -> u32
                );
                let filter = api!(
                    lib,
                    FPDFSignatureObj_GetSubFilter,
                    unsafe extern "C" fn(Handle, *mut u8, u32) -> u32
                );
                let level = api!(
                    lib,
                    FPDFSignatureObj_GetDocMDPPermission,
                    unsafe extern "C" fn(Handle) -> u32
                );
                for i in 0..signatures.min(100) {
                    let sig = get(doc, i);
                    if sig.is_null() {
                        out.signatures.push(vec![("Details", "Unavailable".into())]);
                        continue;
                    }
                    out.signatures.push(vec![
                        ("Reported time", narrow(|p, n| time(sig, p, n))),
                        ("Reason", wide(|p, n| reason(sig, p, n))),
                        ("Subfilter", narrow(|p, n| filter(sig, p, n))),
                        (
                            "DocMDP",
                            match level(sig) {
                                1 => "No changes",
                                2 => "Form filling",
                                3 => "Forms and comments",
                                _ => "Unspecified",
                            }
                            .into(),
                        ),
                    ]);
                }
            }
            let count = api!(
                lib,
                FPDFPage_CountObjects,
                unsafe extern "C" fn(Handle) -> i32
            );
            let object = api!(
                lib,
                FPDFPage_GetObject,
                unsafe extern "C" fn(Handle, i32) -> Handle
            );
            let kind = api!(
                lib,
                FPDFPageObj_GetType,
                unsafe extern "C" fn(Handle) -> i32
            );
            let children = api!(
                lib,
                FPDFFormObj_CountObjects,
                unsafe extern "C" fn(Handle) -> i32
            );
            let child = api!(
                lib,
                FPDFFormObj_GetObject,
                unsafe extern "C" fn(Handle, u32) -> Handle
            );
            let font = api!(
                lib,
                FPDFTextObj_GetFont,
                unsafe extern "C" fn(Handle) -> Handle
            );
            let name = api!(
                lib,
                FPDFFont_GetBaseFontName,
                unsafe extern "C" fn(Handle, *mut u8, u32) -> u32
            );
            let embedded = api!(
                lib,
                FPDFFont_GetIsEmbedded,
                unsafe extern "C" fn(Handle) -> i32
            );
            let flags = api!(lib, FPDFFont_GetFlags, unsafe extern "C" fn(Handle) -> i32);
            let mut budget = 100_000;
            'scan: for i in 0..field!(FPDF_GetPageCount).min(50) {
                let Ok(page) = self.page_handle(doc, i) else {
                    out.incomplete = true;
                    continue;
                };
                let mut seen = std::collections::HashSet::new();
                for j in 0..count(page.0) {
                    let parent = object(page.0, j);
                    if parent.is_null() {
                        continue;
                    }
                    let form = kind(parent) == 5;
                    for k in 0..if form { children(parent) } else { 1 } {
                        if budget == 0 {
                            out.incomplete = true;
                            break 'scan;
                        }
                        budget -= 1;
                        let obj = if form {
                            child(parent, k as u32)
                        } else {
                            parent
                        };
                        if obj.is_null() || kind(obj) != 1 {
                            continue;
                        }
                        let f = font(obj);
                        if f.is_null() || !seen.insert(f) {
                            continue;
                        }
                        let key = narrow(|p, n| name(f, p, n));
                        if key.is_empty() {
                            continue;
                        }
                        let mut info = vec![match embedded(f) {
                            1 => "Embedded",
                            0 => "Not embedded",
                            _ => "Unknown",
                        }];
                        let bits = flags(f);
                        if bits >= 0 {
                            for (bit, label) in [
                                (1, "monospace"),
                                (2, "serif"),
                                (8, "script"),
                                (64, "italic"),
                                (0x40000, "bold"),
                            ] {
                                if bits & bit != 0 {
                                    info.push(label);
                                }
                            }
                        }
                        out.fonts.insert(key, info.join(", "));
                    }
                }
            }
        }
        Ok(out)
    }
}
