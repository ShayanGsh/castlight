//! `castlight-sign` command-line tool.
//!
//! `keygen` creates a new update signing key outside the repository, `sign`
//! signs a release file with the key in `CASTLIGHT_UPDATE_KEY`, and `verify`
//! checks a file against a public key. This tool never prints private key
//! material.

use std::path::PathBuf;
use std::process::ExitCode;

use castlight_sign::{signature_file_contents, signature_path};

const USAGE: &str = "\
castlight-sign - sign and verify Castlight updates

USAGE:
    castlight-sign keygen --out <path>
    castlight-sign sign <file>
    castlight-sign verify <file> --pubkey <base64 public key>

`keygen` refuses to overwrite files and to write inside a git repository.
`sign` reads the base64 private key from CASTLIGHT_UPDATE_KEY and writes
<file>.sig. `verify` exits 0 when the signature is valid and 1 otherwise.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("keygen") => cmd_keygen(&args[1..]),
        Some("sign") => cmd_sign(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_keygen(args: &[String]) -> Result<(), String> {
    let mut out = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--out" => {
                let value = it.next().ok_or("--out needs a path")?;
                out = Some(PathBuf::from(value));
            }
            other => return Err(format!("unknown option `{other}`")),
        }
    }
    let out = out.ok_or("missing --out <path>")?;

    let public_key = castlight_sign::keygen(&out).map_err(|e| e.to_string())?;

    println!("public key: {public_key}");
    println!();
    println!("Next steps:");
    println!("1. Put the public key above into crates/castlight-sign/update-public-key.txt and commit it.");
    println!(
        "2. Upload the private key as a repository secret and back the file up somewhere safe:"
    );
    println!(
        "   gh secret set CASTLIGHT_UPDATE_KEY --repo ShayanGsh/castlight < {}",
        out.display()
    );
    Ok(())
}

fn cmd_sign(args: &[String]) -> Result<(), String> {
    let file = single_file(args, "sign")?;
    let private_key = std::env::var("CASTLIGHT_UPDATE_KEY").map_err(|_| {
        "CASTLIGHT_UPDATE_KEY is not set; it must hold the base64 private key".to_owned()
    })?;
    let bytes =
        std::fs::read(&file).map_err(|e| format!("could not read {}: {e}", file.display()))?;

    let signature = castlight_sign::sign(&private_key, &bytes).map_err(|e| e.to_string())?;
    let contents = signature_file_contents(&signature).map_err(|e| e.to_string())?;
    let path = signature_path(&file);
    std::fs::write(&path, contents)
        .map_err(|e| format!("could not write {}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let mut file = None;
    let mut public_key = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--pubkey" => {
                public_key = Some(it.next().ok_or("--pubkey needs a value")?.clone());
            }
            other if other.starts_with("--") => return Err(format!("unknown option `{other}`")),
            path => {
                if file.is_some() {
                    return Err("verify takes exactly one file".to_owned());
                }
                file = Some(PathBuf::from(path));
            }
        }
    }
    let file = file.ok_or("missing <file>")?;
    let public_key = public_key.ok_or("missing --pubkey <base64 public key>")?;

    let path = signature_path(&file);
    let signature = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let bytes =
        std::fs::read(&file).map_err(|e| format!("could not read {}: {e}", file.display()))?;

    if castlight_sign::verify_signature_file(&public_key, &bytes, &signature) {
        println!("signature valid");
        Ok(())
    } else {
        Err("signature verification failed".to_owned())
    }
}

fn single_file(args: &[String], command: &str) -> Result<PathBuf, String> {
    match args {
        [file] if !file.starts_with('-') => Ok(PathBuf::from(file)),
        [] => Err(format!("missing <file>\n\n{USAGE}")),
        [file] => Err(format!("`{file}` looks like an option, expected a file")),
        _ => Err(format!("`{command}` takes exactly one file")),
    }
}
