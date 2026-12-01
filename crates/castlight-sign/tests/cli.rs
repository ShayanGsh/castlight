//! End-to-end checks for the `castlight-sign` binary.
//!
//! The keys are generated in memory for each test and written nowhere; only
//! the release file and its signature touch the workspace target folder.

use std::path::PathBuf;
use std::process::{Command, Output};

use castlight_sign::{generate_keypair, signature_path, KeyPair};

fn scratch_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("cli-tests");
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn run(args: &[&str], key: Option<&KeyPair>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_castlight-sign"));
    command.args(args);
    if let Some(key) = key {
        command.env("CASTLIGHT_UPDATE_KEY", key.private_key());
    } else {
        command.env_remove("CASTLIGHT_UPDATE_KEY");
    }
    command.output().expect("run castlight-sign")
}

#[test]
fn sign_and_verify_round_trip() {
    let pair = generate_keypair();
    let dir = scratch_dir();
    let file = dir.join(format!("Castlight-Setup-{}.exe", std::process::id()));
    std::fs::write(&file, b"pretend setup payload").expect("write setup");
    let file_arg = file.to_str().expect("utf-8 path");

    let signed = run(&["sign", file_arg], Some(&pair));
    assert!(
        signed.status.success(),
        "sign failed: {}",
        String::from_utf8_lossy(&signed.stderr)
    );
    let stdout = String::from_utf8_lossy(&signed.stdout);
    let stderr = String::from_utf8_lossy(&signed.stderr);
    assert!(!stdout.contains(pair.private_key()));
    assert!(!stderr.contains(pair.private_key()));

    let signature = signature_path(&file);
    assert!(signature.exists(), "sign must write <file>.sig");

    let verified = run(&["verify", file_arg, "--pubkey", pair.public_key()], None);
    assert!(
        verified.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verified.stderr)
    );

    let other = generate_keypair();
    let rejected = run(&["verify", file_arg, "--pubkey", other.public_key()], None);
    assert_eq!(rejected.status.code(), Some(1));

    std::fs::remove_file(&file).expect("remove setup");
    std::fs::remove_file(&signature).expect("remove signature");
}

#[test]
fn sign_without_the_key_fails() {
    let dir = scratch_dir();
    let file = dir.join(format!("no-key-{}.exe", std::process::id()));
    std::fs::write(&file, b"payload").expect("write file");

    let output = run(&["sign", file.to_str().unwrap()], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("CASTLIGHT_UPDATE_KEY"));

    let _ = std::fs::remove_file(file);
}
