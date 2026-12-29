//! Downloads over HTTPS with the network stack of Windows (proxy settings and certificates included).

use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { _ = WinHttpCloseHandle(self.0) };
        }
    }
}

/// Fetches an address. Only `https` is allowed. `limit` is the largest answer in bytes.
pub fn get(url: &str, limit: usize) -> Result<(u32, Vec<u8>), String> {
    let rest = url.strip_prefix("https://").ok_or("only https addresses are allowed")?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(cut);
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| "bad port")?),
        None => (host, 443u16),
    };
    if host.is_empty() || host.contains('@') {
        return Err("bad address".into());
    }
    let e = |e: windows::core::Error| e.to_string();
    unsafe {
        let s = Handle(WinHttpOpen(w!("AsciiLive"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if s.0.is_null() {
            return Err("WinHTTP is not available".into());
        }
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 15_000, 30_000).map_err(e)?;
        let c = Handle(WinHttpConnect(s.0, &HSTRING::from(host), port, 0));
        let r = Handle(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return Err("no connection".into());
        }
        // Packed answers save a lot with JSON. Not "deflate": Windows gives up on such answers of the weather service.
        let gzip = WINHTTP_DECOMPRESSION_FLAG_GZIP.to_ne_bytes();
        _ = WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DECOMPRESSION, Some(&gzip));
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).map_err(e)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(e)?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as _), &mut n, std::ptr::null_mut()).map_err(e)?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 << 10];
        loop {
            let mut got = 0;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut got).map_err(e)?;
            if got == 0 {
                return Ok((status, out));
            }
            if out.len() + got as usize > limit {
                return Err("answer too large".into());
            }
            out.extend_from_slice(&buf[..got as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_secure_addresses() {
        assert!(super::get("http://example.com/", 100).is_err());
        assert!(super::get("file:///c:/x", 100).is_err());
        assert!(super::get("https://user@host/", 100).is_err());
    }

    /// Needs the internet: `cargo test weather -- --ignored`
    #[test]
    #[ignore]
    fn weather() {
        for url in ["https://geocoding-api.open-meteo.com/v1/search?name=Berlin&count=1", "https://api.open-meteo.com/v1/forecast?latitude=52.52&longitude=13.41&current=temperature_2m,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=4&timezone=auto"] {
            let t = std::time::Instant::now();
            let r = super::get(url, 1 << 20).map(|r| (r.0, r.1.len()));
            println!("{r:?} {:?}", t.elapsed());
            assert!(r.is_ok_and(|r| r.0 == 200 && r.1 > 100));
        }
    }
}
