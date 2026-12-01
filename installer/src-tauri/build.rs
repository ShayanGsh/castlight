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
    let payload_source = env::var_os("CASTLIGHT_PAYLOAD")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    match payload_source.as_ref() {
        Some(source) => {
            println!("cargo:rerun-if-changed={}", source.display());
            fs::copy(source, &payload).unwrap_or_else(|e| {
                panic!(
                    "could not copy CASTLIGHT_PAYLOAD {} to {}: {e}",
                    source.display(),
                    payload.display()
                )
            });
        }
        None => fs::write(&payload, b"").expect("could not write the empty dev payload"),
    }

    // GNU-toolchain builds link WebView2Loader.dll dynamically and it has to
    // sit next to the app executable. Embed it when the build points at one
    // explicitly, otherwise pick up the copy that the linker left next to the
    // payload. MSVC payloads have no such file and get an empty placeholder.
    println!("cargo:rerun-if-env-changed=CASTLIGHT_PAYLOAD_WEBVIEW2_LOADER");
    let loader = out_dir.join("webview2-loader.dll");
    let loader_source = env::var_os("CASTLIGHT_PAYLOAD_WEBVIEW2_LOADER")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            payload_source.as_ref().and_then(|source| {
                let candidate = source.parent()?.join("WebView2Loader.dll");
                candidate.is_file().then_some(candidate)
            })
        });
    match loader_source {
        Some(source) => {
            println!("cargo:rerun-if-changed={}", source.display());
            fs::copy(&source, &loader).unwrap_or_else(|e| {
                panic!(
                    "could not copy CASTLIGHT_PAYLOAD_WEBVIEW2_LOADER {} to {}: {e}",
                    source.display(),
                    loader.display()
                )
            });
        }
        None => fs::write(&loader, b"").expect("could not write the empty loader placeholder"),
    }

    tauri_build::try_build(tauri_build::Attributes::new()).expect("failed to run tauri-build");
}
