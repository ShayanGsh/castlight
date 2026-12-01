use std::path::{Path, PathBuf};

use super::*;

const FILE: &[u8] = b"pretend this is a setup executable";

/// A throwaway directory inside the workspace target folder.
fn scratch_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("sign-tests");
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[test]
fn round_trip() {
    let pair = generate_keypair();
    let signature = sign(pair.private_key(), FILE).expect("sign");
    assert!(verify(pair.public_key(), FILE, &signature));

    let contents = signature_file_contents(&signature).expect("format signature file");
    assert_eq!(contents.lines().count(), 1);
    assert!(contents.starts_with(&format!("{FORMAT_VERSION} ")));
    assert_eq!(parse_signature_file(&contents).expect("parse"), signature);
    assert!(verify_signature_file(pair.public_key(), FILE, &contents));
}

#[test]
fn tampered_file_fails() {
    let pair = generate_keypair();
    let signature = sign(pair.private_key(), FILE).expect("sign");
    let mut tampered = FILE.to_vec();
    tampered[0] ^= 0x01;
    assert!(!verify(pair.public_key(), &tampered, &signature));
    assert!(!verify(pair.public_key(), b"", &signature));
}

#[test]
fn wrong_key_fails() {
    let pair = generate_keypair();
    let other = generate_keypair();
    let signature = sign(pair.private_key(), FILE).expect("sign");
    assert!(!verify(other.public_key(), FILE, &signature));
    // Malformed keys and signatures are rejected rather than trusted.
    assert!(!verify("not base64", FILE, &signature));
    assert!(!verify(pair.public_key(), FILE, "not base64"));
}

#[test]
fn wrong_format_version_fails() {
    let pair = generate_keypair();
    let signature = sign(pair.private_key(), FILE).expect("sign");

    let bad_file = format!("castlight-update-v2 {signature}\n");
    let err = parse_signature_file(&bad_file).expect_err("wrong version must not parse");
    assert!(matches!(err, Error::UnsupportedVersion(ref v) if v == "castlight-update-v2"));
    assert!(!verify_signature_file(pair.public_key(), FILE, &bad_file));

    // A signature made for a different format version must not verify either.
    let key = decode_private_key(pair.private_key()).expect("decode key");
    let digest = Sha256::digest(FILE);
    let mut message = b"castlight-update-v2\n".to_vec();
    message.extend_from_slice(&digest);
    let other_signature = encode_signature(&key.sign(&message));
    assert!(!verify(pair.public_key(), FILE, &other_signature));
}

#[test]
fn keygen_refuses_paths_inside_a_git_repo() {
    let dir = scratch_dir();
    let out = dir.join(format!("keygen-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);

    let err = keygen(&out).expect_err("keygen must refuse the repository");
    assert!(matches!(err, Error::InsideGitRepo(_)));
    assert!(!out.exists(), "keygen must not leave a key behind");
}

#[test]
fn keygen_refuses_to_overwrite() {
    let dir = scratch_dir();
    let out = dir.join(format!("existing-{}.txt", std::process::id()));
    std::fs::write(&out, b"do not replace me").expect("write existing file");

    let err = keygen(&out).expect_err("keygen must refuse to overwrite");
    assert!(matches!(err, Error::AlreadyExists(_)));
    assert_eq!(std::fs::read(&out).unwrap(), b"do not replace me");

    std::fs::remove_file(&out).expect("remove existing file");
}

#[test]
fn key_files_are_32_byte_base64() {
    let pair = generate_keypair();
    assert_eq!(
        decode_private_key(pair.private_key())
            .expect("private key")
            .as_bytes()
            .len(),
        32
    );
    assert_eq!(
        decode_public_key(pair.public_key())
            .expect("public key")
            .as_bytes()
            .len(),
        32
    );
    assert_eq!(
        public_key_of(pair.private_key()).expect("derive public key"),
        pair.public_key()
    );
}

#[test]
fn signature_path_appends_extension() {
    assert_eq!(
        signature_path(Path::new("release-assets/Castlight-Setup-1.2.3.exe")),
        PathBuf::from("release-assets/Castlight-Setup-1.2.3.exe.sig")
    );
}
