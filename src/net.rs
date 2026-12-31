//! Small HTTPS/HTTP GET built on WinHTTP, so subscriptions work without
//! pulling a TLS stack into the binary.

use std::ffi::c_void;
use std::ptr;

const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const ACCESS_TYPE_NO_PROXY: u32 = 1;
const ACCESS_TYPE_NAMED_PROXY: u32 = 2;
const FLAG_SECURE: u32 = 0x0080_0000;
const QUERY_STATUS_CODE: u32 = 0x0000_0013;
const QUERY_RAW_HEADERS_CRLF: u32 = 0x0000_0016;
const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

/// Every request this app makes has a deadline, in milliseconds.
///
/// Without these the session inherits WinHTTP's own defaults, and the default
/// for name resolution is no deadline at all: a lookup that never answers holds
/// the thread until the request is given up on, which on a tunnel that carries
/// nothing is exactly what the address reading does. The numbers are the ones
/// the app already uses elsewhere for a lookup (5 s) and a dial (10 s), with a
/// shorter receive because a subscription or a JSON answer is small.
pub const TIMEOUT_RESOLVE_MS: i32 = 5_000;
pub const TIMEOUT_CONNECT_MS: i32 = 10_000;
pub const TIMEOUT_SEND_MS: i32 = 10_000;
pub const TIMEOUT_RECEIVE_MS: i32 = 15_000;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        proxy_bypass: *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpConnect(session: *mut c_void, server: *const u16, port: u16, reserved: u32) -> *mut c_void;
    fn WinHttpSetTimeouts(
        session: *mut c_void,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpOpenRequest(
        connect: *mut c_void,
        verb: *const u16,
        object: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept_types: *const *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpSendRequest(
        request: *mut c_void,
        headers: *const u16,
        headers_len: u32,
        optional: *mut c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
    fn WinHttpReadData(request: *mut c_void, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
    fn WinHttpQueryHeaders(
        request: *mut c_void,
        info_level: u32,
        name: *const u16,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split_url(url: &str) -> Result<(bool, String, u16, String), String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "the address must start with http:// or https://".to_string())?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err("only http and https addresses work here".into()),
    };
    let (hostport, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    if hostport.is_empty() {
        return Err("that address has no host".into());
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>().unwrap_or(if secure { 443 } else { 80 }),
        ),
        None => (hostport.to_string(), if secure { 443 } else { 80 }),
    };
    Ok((secure, host, port, path))
}

pub fn fetch_text(url: &str) -> Result<String, String> {
    fetch_with(url, None, true).map(|f| f.text)
}

/// A fetched body and the response headers, which is where a subscription
/// keeps its title, its quota and how often it wants to be refreshed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fetched {
    pub text: String,
    pub headers: Vec<(String, String)>,
}

/// Download a subscription: the body plus its headers.
pub fn fetch_subscription(url: &str) -> Result<Fetched, String> {
    fetch_with(url, None, true)
}

/// The same, asked as a named client. A panel decides what to answer by the
/// client that asks, so the retry path asks as a name the panel knows.
pub fn fetch_subscription_as(url: &str, agent: &str) -> Result<Fetched, String> {
    fetch_as(url, None, true, "GET", agent)
}

/// The raw header block WinHTTP hands back, split into pairs. Pure, so the
/// parsing is tested here instead of only on a machine that can make a request.
pub fn parse_header_block(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.split("\r\n") {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with("HTTP/") {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            if !k.is_empty() {
                out.push((k.to_string(), v.trim().to_string()));
            }
        }
    }
    out
}

/// Read a URL with no proxy at all: in VPN mode that means the request leaves
/// through the tunnel adapter, which is how the public address is read.
pub fn fetch_text_direct(url: &str) -> Result<String, String> {
    fetch_with(url, None, false).map(|f| f.text)
}

/// Read a URL through a named proxy, used in proxy mode so the request goes
/// through the core instead of straight out of the machine.
pub fn fetch_text_via(url: &str, proxy: &str) -> Result<String, String> {
    fetch_with(url, Some(proxy), false).map(|f| f.text)
}

/// The response headers of a HEAD request: how a check asks a server whether
/// something changed without downloading the file. Nothing but the headers
/// comes back, so nothing is downloaded, replaced or re-addressed.
pub fn head_headers(url: &str) -> Result<Vec<(String, String)>, String> {
    fetch_verb(url, None, true, "HEAD").map(|f| f.headers)
}

fn fetch_with(url: &str, proxy: Option<&str>, auto: bool) -> Result<Fetched, String> {
    fetch_verb(url, proxy, auto, "GET")
}

fn fetch_verb(url: &str, proxy: Option<&str>, auto: bool, verb: &str) -> Result<Fetched, String> {
    fetch_as(url, proxy, auto, verb, crate::net::OUR_AGENT)
}

/// This app's own name as the client that asks for something.
pub const OUR_AGENT: &str = "V2RayRust/1.0";

/// The same request, as a named client.
///
/// A subscription panel answers by the client that asks, so the name is a
/// request parameter and not a detail: an unknown name can get a page, an
/// "app not supported" line, or a shorter list. Everything else - deadlines,
/// the proxy mode, the verb - is unchanged.
pub fn fetch_as(
    url: &str,
    proxy: Option<&str>,
    auto: bool,
    verb: &str,
    agent_name: &str,
) -> Result<Fetched, String> {
    let (secure, host, port, path) = split_url(url.trim())?;
    let agent = wide(agent_name);
    let hostw = wide(&host);
    let pathw = wide(&path);
    let verb = wide(verb);

    let proxyw = proxy.map(wide);
    let access = if proxy.is_some() {
        ACCESS_TYPE_NAMED_PROXY
    } else if auto {
        ACCESS_TYPE_AUTOMATIC_PROXY
    } else {
        ACCESS_TYPE_NO_PROXY
    };
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            access,
            proxyw.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("could not open an HTTPS session".into());
        }
        // the deadlines first, so no request on this session can outlive them
        WinHttpSetTimeouts(
            session.0,
            TIMEOUT_RESOLVE_MS,
            TIMEOUT_CONNECT_MS,
            TIMEOUT_SEND_MS,
            TIMEOUT_RECEIVE_MS,
        );
        let connect = Handle(WinHttpConnect(session.0, hostw.as_ptr(), port, 0));
        if connect.0.is_null() {
            return Err(format!("could not connect to {host}"));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            pathw.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            if secure { FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return Err("could not build the request".into());
        }
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) == 0 {
            return Err(format!("could not send the request to {host}"));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(format!("{host} did not answer"));
        }

        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        let ok = WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE | QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            ptr::null_mut(),
        );
        if ok == 0 {
            return Err("could not read the HTTP status".into());
        }
        if status != 200 {
            return Err(format!("the server answered HTTP {status}"));
        }

        // the response headers, which is where a subscription says what it is
        let mut raw_headers = String::new();
        let mut hlen: u32 = 0;
        let _ = WinHttpQueryHeaders(
            request.0,
            QUERY_RAW_HEADERS_CRLF,
            ptr::null(),
            ptr::null_mut(),
            &mut hlen,
            ptr::null_mut(),
        );
        if hlen > 0 {
            let mut hbuf = vec![0u16; (hlen as usize / 2) + 2];
            let mut hbytes = (hbuf.len() * 2) as u32;
            let got = WinHttpQueryHeaders(
                request.0,
                QUERY_RAW_HEADERS_CRLF,
                ptr::null(),
                hbuf.as_mut_ptr() as *mut c_void,
                &mut hbytes,
                ptr::null_mut(),
            );
            if got != 0 {
                let chars = (hbytes as usize / 2).min(hbuf.len());
                raw_headers = String::from_utf16_lossy(&hbuf[..chars]);
            }
        }
        let headers = parse_header_block(&raw_headers);

        let mut body: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read,
            ) == 0
            {
                return Err("the download stopped early".into());
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > 8 * 1024 * 1024 {
                return Err("that file is larger than 8 MB, which is not a subscription".into());
            }
        }
        Ok(Fetched {
            text: String::from_utf8_lossy(&body).to_string(),
            headers,
        })
    }
}

/// Download a URL and return how many bytes actually arrived, without keeping
/// them. The accounting check uses this: the number has to be the real size of
/// what crossed the tunnel, not an estimate of it.
pub fn count_download(url: &str, proxy: Option<&str>, stop_at: usize) -> Result<usize, String> {
    let (secure, host, port, path) = split_url(url.trim())?;
    let agent = wide("V2RayRust/1.0");
    let hostw = wide(&host);
    let pathw = wide(&path);
    let verb = wide("GET");
    let proxyw = proxy.map(wide);
    let access = if proxy.is_some() {
        ACCESS_TYPE_NAMED_PROXY
    } else {
        ACCESS_TYPE_NO_PROXY
    };
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            access,
            proxyw.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
            ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("could not open a session".into());
        }
        let connect = Handle(WinHttpConnect(session.0, hostw.as_ptr(), port, 0));
        if connect.0.is_null() {
            return Err(format!("could not connect to {host}"));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            pathw.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            if secure { FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return Err("could not build the request".into());
        }
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) == 0 {
            return Err(format!("could not send the request to {host}"));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(format!("{host} did not answer"));
        }
        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        let ok = WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE | QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            ptr::null_mut(),
        );
        if ok == 0 {
            return Err("could not read the HTTP status".into());
        }
        if status != 200 {
            return Err(format!("the server answered HTTP {status}"));
        }
        let mut got = 0usize;
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read,
            ) == 0
            {
                return Err(format!("the download stopped after {got} bytes"));
            }
            if read == 0 {
                break;
            }
            got += read as usize;
            if got >= stop_at {
                break;
            }
        }
        Ok(got)
    }
}

/// Download a file to disk and return what arrived: the byte count and the
/// sha256 of those exact bytes.
///
/// The bytes are hashed as they are written, so the digest is of what landed on
/// disk rather than of what was meant to. Nothing is verified here - the caller
/// compares the digest with the one the release published, and a mismatch is a
/// file it deletes rather than one it trusts.
pub fn download_to(
    url: &str,
    path: &std::path::Path,
    stop_at: usize,
    progress: &mut dyn FnMut(u64),
) -> Result<(u64, String), String> {
    let (secure, host, port, path_part) = split_url(url.trim())?;
    let agent = wide("V2RayRust/1.0");
    let hostw = wide(&host);
    let pathw = wide(&path_part);
    let verb = wide("GET");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not make the folder: {e}"))?;
    }
    let mut file = std::fs::File::create(path).map_err(|e| format!("could not open the file: {e}"))?;
    let mut hash = crate::sha256::Sha256::new();
    use std::io::Write as _;
    let mut got: u64 = 0;
    unsafe {
        let session = Handle(WinHttpOpen(agent.as_ptr(), ACCESS_TYPE_NO_PROXY, ptr::null(), ptr::null(), 0));
        if session.0.is_null() {
            return Err("could not open a session".into());
        }
        let connect = Handle(WinHttpConnect(session.0, hostw.as_ptr(), port, 0));
        if connect.0.is_null() {
            return Err(format!("could not connect to {host}"));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            pathw.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            if secure { FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return Err("could not build the request".into());
        }
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) == 0 {
            return Err(format!("could not send the request to {host}"));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(format!("{host} did not answer"));
        }
        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        let ok = WinHttpQueryHeaders(
            request.0,
            QUERY_STATUS_CODE | QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            ptr::null_mut(),
        );
        if ok == 0 {
            return Err("could not read the HTTP status".into());
        }
        if status != 200 {
            return Err(format!("the server answered HTTP {status}"));
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read: u32 = 0;
            if WinHttpReadData(request.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut read) == 0 {
                return Err(format!("the download stopped after {got} bytes"));
            }
            if read == 0 {
                break;
            }
            let n = read as usize;
            if got as usize + n > stop_at {
                return Err(format!("the file is larger than {stop_at} bytes, which is not the core"));
            }
            file.write_all(&buf[..n]).map_err(|e| format!("could not write the file: {e}"))?;
            hash.update(&buf[..n]);
            got += n as u64;
            progress(got);
        }
    }
    file.flush().map_err(|e| format!("could not finish the file: {e}"))?;
    Ok((got, hash.hex()))
}

#[cfg(test)]
mod tests {
    use super::parse_header_block;

    #[test]
    fn a_header_block_splits_into_pairs_and_skips_the_status_line() {
        let raw = "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nprofile-title: base64:2YTYqNmH\r\nsubscription-userinfo: upload=1; download=2; total=3; expire=0\r\n\r\n";
        let h = parse_header_block(raw);
        assert_eq!(h.len(), 3, "{h:?}");
        assert_eq!(h[0].0, "Content-Type");
        assert_eq!(h[1].0, "profile-title");
        assert_eq!(h[2].0, "subscription-userinfo");
        assert!(h.iter().all(|(_, v)| !v.is_empty()));
    }
}
