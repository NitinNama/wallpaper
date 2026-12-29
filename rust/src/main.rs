mod bench;
mod canvas;
mod cells;
mod grid;
mod image;
mod js;
mod net;
mod page;
mod patches;
mod rewrite;
mod text;
mod webgl;

pub fn log(s: &str) {
    eprintln!("{s}");
}

/// Folder of the program.
pub fn base_dir() -> std::path::PathBuf {
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--render") {
        std::process::exit(bench::run(&args[1..]));
    }
}
