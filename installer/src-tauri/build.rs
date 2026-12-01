use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // Same MinGW-w64 problem as the app: GCC's spec appends its own
    // `default-manifest.o` to every PE link, which cannot be merged with
    // Tauri's manifest. Reuse the app's spec fragment instead of duplicating it.
    if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        let spec = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src-tauri/mingw-no-default-manifest.spec");
        println!("cargo:rerun-if-changed={}", spec.display());
        println!("cargo:rustc-link-arg=-specs={}", spec.display());
    }

    // The application payload is embedded in the setup executable. Without
    // `CASTLIGHT_PAYLOAD` (dev builds, tests, clippy) the payload is an empty
    // file, which the setup app reports as a development build.
    println!("cargo:rerun-if-env-changed=CASTLIGHT_PAYLOAD");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let payload = out_dir.join("payload.exe");
    match env::var_os("CASTLIGHT_PAYLOAD") {
        Some(source) => {
            let source = PathBuf::from(source);
            println!("cargo:rerun-if-changed={}", source.display());
            fs::copy(&source, &payload).unwrap_or_else(|e| {
                panic!(
                    "could not copy CASTLIGHT_PAYLOAD {} to {}: {e}",
                    source.display(),
                    payload.display()
                )
            });
        }
        None => fs::write(&payload, b"").expect("could not write the empty dev payload"),
    }

    tauri_build::try_build(tauri_build::Attributes::new()).expect("failed to run tauri-build");
}
