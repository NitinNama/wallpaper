//! Puts the icon, the manifest and the version into the program.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    let v = env!("CARGO_PKG_VERSION");
    let numbers = v.split('-').next().unwrap_or(v).replace('.', ",");
    _ = embed_resource::compile("assets/app.rc", [format!("VERSION_TEXT=\"{v}\""), format!("VERSION_NUMBERS={numbers},0")]).manifest_required();
}
