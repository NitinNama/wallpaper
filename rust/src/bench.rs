//! `asciilive --render <folder> [options]`: runs a wallpaper without a window. For tests, comparisons and measuring.
//!
//! * `--png <file>`      saves the last picture
//! * `--size <w>x<h>`    size in pixels, 1920x1080 without it
//! * `--query <text>`    settings of the page, e.g. `still=1&theme=amber`
//! * `--seconds <n>`     simulated time to run, 2 without it
//! * `--real`            runs in real time instead of as fast as possible
//! * `--wait <n>`        real seconds to wait for downloads
//! * `--quick`           uses QuickJS instead of the engine of Windows
//! * `--strong`          uses the graphics chip with the most memory
//! * `--before <file>`   script that runs before the page

use crate::{js, page, webgl};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Private memory and working set of this process in MB
pub fn memory() -> (f64, f64) {
    use windows::Win32::System::ProcessStatus::*;
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe { _ = GetProcessMemoryInfo(windows::Win32::System::Threading::GetCurrentProcess(), &mut m as *mut _ as _, size_of_val(&m) as u32) };
    (m.PrivateUsage as f64 / 1048576.0, m.WorkingSetSize as f64 / 1048576.0)
}

pub fn run(args: &[String]) -> i32 {
    let opt = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let Some(dir) = args.first().map(PathBuf::from).filter(|d| d.join("index.html").is_file()) else {
        eprintln!("--render <folder with index.html>");
        return 2;
    };
    let size = opt("--size").unwrap_or("1920x1080".into());
    let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920, 1080));
    let id = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let real = args.iter().any(|a| a == "--real");
    let o = page::Options {
        shared: dir.join("../_shared"),
        dir,
        url: format!("https://builtin.asciilive.example/{id}/index.html?{}", opt("--query").unwrap_or_default()),
        lang: "en".into(),
        w,
        h,
        dpr: opt("--dpr").and_then(|d| d.parse().ok()).unwrap_or(1.0),
        storage: None,
        out: page::Out::Memory,
        simulated: !real,
        interpreter: args.iter().any(|a| a == "--quick"),
        network: page::Network::Weather,
        before: opt("--before").and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default(),
    };
    webgl::prefer_strong(args.iter().any(|a| a == "--strong"));
    let t0 = Instant::now();
    if let Err(e) = page::open(o) {
        eprintln!("{id}: {e}");
        return 1;
    }
    let started = t0.elapsed().as_secs_f64() * 1000.0;
    page::pump();
    if let Some(s) = opt("--wait").and_then(|s| s.parse().ok()) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs_f64(s) {
            std::thread::sleep(Duration::from_millis(50));
            page::pump();
        }
    }
    let first = t0.elapsed().as_secs_f64() * 1000.0;
    let seconds: f64 = opt("--seconds").and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let (mut frames, t1) = (0, Instant::now());
    let mut worst = 0f64;
    page::DRAWING.set(0.0);
    while page::now() < seconds * 1000.0 && page::wants_to_go().is_none() {
        let t = Instant::now();
        let next = page::pump();
        worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
        if !next.is_finite() {
            break;
        }
        if real {
            std::thread::sleep(Duration::from_secs_f64((next.max(0.5) / 1000.0).min(0.1)));
        } else {
            page::advance(next.max(0.5));
        }
        frames += 1;
    }
    let per = t1.elapsed().as_secs_f64() * 1000.0 / frames.max(1) as f64;
    let (private, set) = memory();
    let ok = page::painted() && page::fails() == 0;
    let engine = if js::engine() == js::Engine::Chakra { "chakra" } else { "quickjs" };
    let gl = if webgl::shown().is_some() { "window" } else if webgl::in_use() { "hidden" } else { "-" };
    println!("{id}\t{}\t{engine}\t{gl}\tstart {started:.0}\tfirst {first:.0}\tframes {frames}\tms {per:.2}\tgrid {:.2}\tworst {worst:.1}\tprivate {private:.0}\tset {set:.0}\tjs {:.0}", if ok { "ok" } else { "BAD" }, page::DRAWING.get() / frames.max(1) as f64, js::memory() as f64 / 1048576.0);
    if let (Some(f), Some((w, h, px))) = (opt("--png"), page::picture()) {
        let p = tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap();
        if let Err(e) = p.save_png(&f) {
            eprintln!("{f}: {e}");
            return 1;
        }
    }
    page::close();
    if ok { 0 } else { 1 }
}
