//! Pictures through the Windows Imaging Component, which reads JPEG, PNG, WebP, GIF and whatever else Windows knows.

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Interface, Result};

pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// Premultiplied RGBA
    pub rgba: Vec<u8>,
}

/// Longest side kept in memory. More never shows up in a character grid, but a phone photo would take 200 MB.
const LIMIT: u32 = 3000;

pub fn factory() -> Result<IWICImagingFactory> {
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

pub fn load(path: &std::path::Path) -> Result<Picture> {
    unsafe {
        let f = factory()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        convert(&f, &d.GetFrame(0)?.cast()?, orientation(&d))
    }
}

pub fn decode(data: &[u8]) -> Result<Picture> {
    unsafe {
        let f = factory()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(data)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        convert(&f, &d.GetFrame(0)?.cast()?, orientation(&d))
    }
}

/// How the camera was held (Exif), as browsers respect it too
fn orientation(d: &IWICBitmapDecoder) -> WICBitmapTransformOptions {
    unsafe {
        let read = || -> Result<u16> {
            let m = d.GetFrame(0)?.GetMetadataQueryReader()?;
            let mut v = Default::default();
            m.GetMetadataByName(windows::core::w!("/app1/ifd/{ushort=274}"), &mut v)?;
            u16::try_from(&v)
        };
        match read().unwrap_or(1) {
            2 => WICBitmapTransformFlipHorizontal,
            3 => WICBitmapTransformRotate180,
            4 => WICBitmapTransformFlipVertical,
            6 => WICBitmapTransformRotate90,
            8 => WICBitmapTransformRotate270,
            _ => WICBitmapTransformRotate0,
        }
    }
}

fn convert(f: &IWICImagingFactory, src: &IWICBitmapSource, turn: WICBitmapTransformOptions) -> Result<Picture> {
    unsafe {
        let mut src = src.clone();
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w.max(h) > LIMIT {
            let k = LIMIT as f64 / w.max(h) as f64;
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, ((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1), WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut src: IWICBitmapSource = c.cast()?;
        if turn != WICBitmapTransformRotate0 {
            // Turning needs random access to the lines
            let all = f.CreateBitmapFromSource(&src, WICBitmapCacheOnLoad)?;
            let r = f.CreateBitmapFlipRotator()?;
            r.Initialize(&all, turn)?;
            src = r.cast()?;
        }
        src.GetSize(&mut w, &mut h)?;
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        src.CopyPixels(std::ptr::null(), w * 4, &mut rgba)?;
        Ok(Picture { w, h, rgba })
    }
}

/// Bytes of a base64 text, spaces and line ends ignored
pub fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut b, mut n) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        b = b << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((b >> n) as u8);
        }
    }
    out
}
pub fn to_base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    d.chunks(3)
        .flat_map(|c| {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            let at = |i: u32| T[(v >> (18 - i * 6) & 63) as usize] as char;
            [at(0), at(1), if c.len() > 1 { at(2) } else { '=' }, if c.len() > 2 { at(3) } else { '=' }]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for s in ["", "a", "ab", "abc", "Hallo Welt!"] {
            assert_eq!(base64(&to_base64(s.as_bytes())), s.as_bytes());
        }
        assert_eq!(to_base64(b"ab"), "YWI=");
    }

    #[test]
    fn a_png_comes_through() {
        let mut p = tiny_skia::Pixmap::new(3, 2).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(200, 100, 50, 255));
        let q = decode(&p.encode_png().unwrap()).unwrap();
        assert_eq!((q.w, q.h), (3, 2));
        assert_eq!(&q.rgba[..4], &[200, 100, 50, 255]);
    }
}
