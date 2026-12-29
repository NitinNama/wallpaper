//! Puts the icon, the manifest and the version into the program.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    let v = env!("CARGO_PKG_VERSION");
    let numbers = v.split('-').next().unwrap_or(v).replace('.', ",");
    embed_resource::compile("assets/app.rc", [format!("VERSION_TEXT={v}"), format!("VERSION_NUMBERS={numbers},0")]).manifest_required().unwrap();

    // GCC adds a manifest of its own, and Windows only reads one of them. An empty object of the same name takes its place.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let out = std::env::var("OUT_DIR").unwrap();
        let mut empty = [0u8; 20];
        empty[..2].copy_from_slice(&0x8664u16.to_le_bytes());
        std::fs::write(format!("{out}/default-manifest.o"), empty).unwrap();
        println!("cargo:rustc-link-arg-bins=-B{out}");
    }
}
