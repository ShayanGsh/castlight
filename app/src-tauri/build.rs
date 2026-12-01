use std::path::Path;

fn main() {
    // MinGW-w64's GCC spec unconditionally appends its own `default-manifest.o`
    // to every PE link. That manifest has no Common-Controls 6.0 dependency,
    // and GNU ld refuses to merge it with Tauri's application manifest
    // (".rsrc merge failure: multiple non-default manifests"). Dropping Tauri's
    // manifest instead is not an option: without ComCtl32 v6 the app dies at
    // startup with STATUS_ENTRYPOINT_NOT_FOUND (0xC0000139).
    //
    // On the GNU toolchain, hand the linker driver a spec that reproduces
    // MinGW's default `*endfile` without `default-manifest.o`, so Tauri's
    // manifest is the only one embedded in the binary.
    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("mingw-no-default-manifest.spec");
        println!("cargo:rerun-if-changed={}", spec.display());
        println!("cargo:rustc-link-arg=-specs={}", spec.display());
    }

    let attributes = tauri_build::Attributes::new();
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
