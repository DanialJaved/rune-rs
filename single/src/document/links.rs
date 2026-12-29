use super::*;
#[derive(Clone, Debug, PartialEq)]
pub enum Destination {
    Page(i32),
    Web(String),
}
pub struct Link {
    pub bounds: [f32; 4],
    pub target: Destination,
}

// Keep the confirmed string identical to the one handed to Windows. Accept
// ASCII DNS names (including punycode) and IP literals. Never dispatch a
// PDF Launch, remote file, script, userinfo or arbitrary URI scheme.
fn web(url: &str) -> bool {
    if url.len() > 8192
        || !url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'<' | b'>'))
    {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.parse::<std::net::SocketAddr>().is_ok() {
        return true;
    }
    if let Some(ip) = authority
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        return ip.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port))
            if port.parse::<u16>().is_ok() && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            host
        }
        Some(_) => return false,
        None => authority,
    };
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    host.len() <= 253
        && host.rsplit('.').next().is_some_and(|s| {
            s.bytes().any(|b| b.is_ascii_alphabetic()) && !s.to_ascii_lowercase().starts_with("0x")
        })
        && host.split('.').all(|s| {
            (1..=63).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Pdf {
    pub(super) fn links(
        &self,
        page: Handle,
        rotation: i32,
        pages: i32,
    ) -> Result<Vec<Link>, &'static str> {
        let lib = &self.lib;
        let mut links = Vec::new();
        unsafe {
            let next = api!(
                lib,
                FPDFLink_Enumerate,
                unsafe extern "C" fn(Handle, *mut i32, *mut Handle) -> i32
            );
            let rect = api!(
                lib,
                FPDFLink_GetAnnotRect,
                unsafe extern "C" fn(Handle, *mut f32) -> i32
            );
            let direct = api!(
                lib,
                FPDFLink_GetDest,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let action = api!(
                lib,
                FPDFLink_GetAction,
                unsafe extern "C" fn(Handle) -> Handle
            );
            let kind = api!(lib, FPDFAction_GetType, unsafe extern "C" fn(Handle) -> u32);
            let dest = api!(
                lib,
                FPDFAction_GetDest,
                unsafe extern "C" fn(Handle, Handle) -> Handle
            );
            let uri = api!(
                lib,
                FPDFAction_GetURIPath,
                unsafe extern "C" fn(Handle, Handle, *mut u8, u32) -> u32
            );
            let index = api!(
                lib,
                FPDFDest_GetDestPageIndex,
                unsafe extern "C" fn(Handle, Handle) -> i32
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
            let point = |x: f32, y: f32| {
                let (mut a, mut b) = (0, 0);
                (x.is_finite()
                    && y.is_finite()
                    && device(
                        page, 0, 0, 100000, 100000, rotation, x as f64, y as f64, &mut a, &mut b,
                    ) != 0)
                    .then_some((a as f32 / 100000., b as f32 / 100000.))
            };
            let mut cursor = 0;
            for _ in 0..8192 {
                let mut link = std::ptr::null_mut();
                if next(page, &mut cursor, &mut link) == 0 || link.is_null() {
                    break;
                }
                let mut r = [0.; 4];
                if rect(link, r.as_mut_ptr()) == 0 {
                    continue;
                }
                let (Some((x, y)), Some((u, v))) = (point(r[0], r[1]), point(r[2], r[3])) else {
                    continue;
                };
                let mut d = direct(self.doc, link);
                let a = action(link);
                let ty = if a.is_null() { 0 } else { kind(a) };
                if d.is_null() && ty == 1 {
                    d = dest(self.doc, a);
                }
                let target = if !d.is_null() {
                    let n = index(self.doc, d);
                    if !(0..pages).contains(&n) {
                        continue;
                    }
                    Destination::Page(n)
                } else if ty == 3 {
                    let n = uri(self.doc, a, std::ptr::null_mut(), 0);
                    if !(2..=8193).contains(&n) {
                        continue;
                    }
                    let mut buf = vec![0; n as usize];
                    if uri(self.doc, a, buf.as_mut_ptr(), n) != n || buf.pop() != Some(0) {
                        continue;
                    }
                    let Ok(url) = String::from_utf8(buf) else {
                        continue;
                    };
                    if !web(&url) {
                        continue;
                    }
                    Destination::Web(url)
                } else {
                    continue;
                };
                links.push(Link {
                    bounds: [x.min(u), y.min(v), x.max(u), y.max(v)],
                    target,
                });
            }
        }
        Ok(links)
    }
}

#[test]
fn web_destinations() {
    for url in [
        "https://example.com/",
        "http://[::1]:8080/",
        "https://example.com:443/a?b=c#d",
    ] {
        assert!(web(url));
    }
    for url in [
        "file:///a",
        "javascript:alert(1)",
        "https://trusted.com@other.org",
        "https:///path",
        "https://a\\b",
        "https://a\nb",
        "https://%61.com",
        "https://a.com:65536",
        "https://a.com/\u{202e}",
    ] {
        assert!(!web(url));
    }
}
