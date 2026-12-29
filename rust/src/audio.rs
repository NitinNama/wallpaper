//! Listens to what the speakers play (WASAPI loopback, never the microphone) and splits it into 48 frequency bands.
//! It only runs while a visible wallpaper needs it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

const BANDS: usize = 48;
const SIZE: usize = 2048;

pub struct Audio(Arc<AtomicBool>);
impl Drop for Audio {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Calls `f` about 30 times a second with a message for the wallpapers until the result is dropped.
pub fn start(f: impl Fn(String) + Send + 'static) -> Audio {
    let stop = Arc::new(AtomicBool::new(false));
    let own = stop.clone();
    std::thread::spawn(move || {
        let mut spectrum = Spectrum::new();
        while !own.load(Ordering::Relaxed) {
            // Ends with an error when headphones are plugged in, then the new device is opened
            if let Err(e) = listen(&own, &mut spectrum, &f) {
                crate::log(&format!("audio: {e}"));
                for _ in 0..20 {
                    if own.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    });
    Audio(stop)
}

fn listen(stop: &AtomicBool, spectrum: &mut Spectrum, f: &impl Fn(String)) -> windows::core::Result<()> {
    unsafe {
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let list: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = list.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let name = device.GetId()?.to_string().unwrap_or_default();
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let (rate, channels, bits, tag) = ((*format).nSamplesPerSec, (*format).nChannels.max(1) as usize, (*format).wBitsPerSample, (*format).wFormatTag);
        let started = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None);
        CoTaskMemFree(Some(format as _));
        started?;
        // Windows mixes in 32 bit floating point; older drivers may give whole numbers
        let float = tag == 3 || (tag == 0xFFFE && bits == 32);
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        spectrum.rate = rate as f64;
        let mut round = 0u32;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(33));
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                for i in 0..frames as usize {
                    let one = |c: usize| {
                        let o = i * channels + c;
                        match bits {
                            _ if silent => 0.0,
                            32 if float => (data as *const f32).add(o).read_unaligned(),
                            16 => (data as *const i16).add(o).read_unaligned() as f32 / 32768.0,
                            32 => (data as *const i32).add(o).read_unaligned() as f32 / 2147483648.0,
                            _ => 0.0,
                        }
                    };
                    spectrum.push((0..channels).map(one).sum::<f32>() / channels as f32);
                }
                capture.ReleaseBuffer(frames)?;
            }
            f(message(spectrum.bands()));
            round += 1;
            // Another device may have become the one that plays
            if round % 60 == 0 && list.GetDefaultAudioEndpoint(eRender, eConsole)?.GetId()?.to_string().unwrap_or_default() != name {
                break;
            }
        }
        client.Stop()
    }
}

fn message(bands: &[f32; BANDS]) -> String {
    let list: Vec<String> = bands.iter().map(|b| ((b * 1000.0).round() / 1000.0).to_string()).collect();
    format!("{{\"type\":\"audio\",\"bands\":[{}]}}", list.join(","))
}

struct Spectrum {
    rate: f64,
    ring: Vec<f32>,
    at: usize,
    fresh: bool,
    gain: f32,
    bands: [f32; BANDS],
}
impl Spectrum {
    fn new() -> Self {
        Self { rate: 48000.0, ring: vec![0.0; SIZE], at: 0, fresh: false, gain: 1.0, bands: [0.0; BANDS] }
    }
    fn push(&mut self, v: f32) {
        self.ring[self.at] = v;
        self.at = (self.at + 1) % SIZE;
        self.fresh = true;
    }

    fn bands(&mut self) -> &[f32; BANDS] {
        if !std::mem::take(&mut self.fresh) {
            // There is no data at all while nothing plays: fade out
            self.bands.iter_mut().for_each(|b| *b *= 0.9);
            return &self.bands;
        }
        let window = |i: usize| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE - 1) as f32).cos();
        let mut x: Vec<(f32, f32)> = (0..SIZE).map(|i| (self.ring[(self.at + i) % SIZE] * window(i), 0.0)).collect();
        fft(&mut x);
        let edge = |b: usize| 40.0 * (16000.0f64 / 40.0).powf(b as f64 / BANDS as f64) * SIZE as f64 / self.rate;
        let raw: [f32; BANDS] = std::array::from_fn(|b| {
            let i0 = (edge(b) as usize).max(1);
            let i1 = (edge(b + 1) as usize).max(i0 + 1).min(SIZE / 2 - 1);
            // The original divides the transform by its length
            let top = x[i0.min(i1)..i1].iter().map(|c| c.0.hypot(c.1) / SIZE as f32).fold(0.0, f32::max);
            // Close to decibels, with high frequencies lifted a little
            (((top * (1.0 + b as f32 * 0.08) + 1e-6).log10() + 4.5) / 4.0).max(0.0)
        });
        // Quiet music fills the picture, too
        let top = raw.iter().copied().fold(0.0, f32::max);
        self.gain = (if top > 0.05 { (self.gain * 0.995).max(top) } else { self.gain * 0.995 }).max(0.3);
        for (b, r) in self.bands.iter_mut().zip(raw) {
            let v = (r / self.gain).clamp(0.0, 1.0);
            *b = if v > *b { v } else { *b * 0.85 + v * 0.15 };
        }
        &self.bands
    }
}

/// Fourier transform in place, for lengths that are powers of two
fn fft(x: &mut [(f32, f32)]) {
    let n = x.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            x.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let (s, c) = (-std::f32::consts::TAU * k as f32 / len as f32).sin_cos();
            for i in (k..n).step_by(len) {
                let (a, b) = (x[i], x[i + half]);
                let t = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                x[i] = (a.0 + t.0, a.1 + t.1);
                x[i + half] = (a.0 - t.0, a.1 - t.1);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
#[test]
fn a_tone_lights_up_its_band() {
    let mut s = Spectrum::new();
    for i in 0..SIZE {
        s.push((std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin() * 0.5);
    }
    let b = *s.bands();
    let top = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
    // 40 * 400^(b / 48) = 1000 at band 25.8
    assert!((25..=26).contains(&top), "{top}");
    assert!(b[top] > 0.99 && b[5] < 0.4, "{b:?}");
}
