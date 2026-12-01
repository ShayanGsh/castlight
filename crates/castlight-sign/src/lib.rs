//! Signing and verification for Castlight updates.
//!
//! The app only installs an update whose setup executable carries a valid
//! Ed25519 signature from the Castlight update key. A release ships a detached
//! signature next to the setup file: `<file>.sig`.
//!
//! The signature covers `castlight-update-v1\n` followed by the SHA-256 digest
//! of the file, so the scheme is versioned and can change without accepting
//! signatures made for a different format. A `.sig` file is one line:
//!
//! ```text
//! castlight-update-v1 <base64 signature>
//! ```
//!
//! Keys are plain base64-encoded 32-byte Ed25519 keys. The private key lives
//! only in the `CASTLIGHT_UPDATE_KEY` repository secret; the public key ships
//! in `update-public-key.txt`.

#![warn(missing_docs)]

use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

/// Version tag that prefixes both the signed message and `.sig` files.
pub const FORMAT_VERSION: &str = "castlight-update-v1";

/// File extension appended to a release file to name its signature.
pub const SIGNATURE_EXTENSION: &str = "sig";

/// Errors returned by the signing helpers.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A key or release file could not be read or written.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// A base64 key did not decode to a 32-byte Ed25519 key.
    #[error("invalid key: {0}")]
    InvalidKey(String),
    /// A signature was not valid base64 or not 64 bytes.
    #[error("invalid signature: {0}")]
    InvalidSignature(String),
    /// A `.sig` file is not in the `castlight-update-v1 <base64>` format.
    #[error("invalid signature file: {0}")]
    InvalidSignatureFile(String),
    /// The signature file names a format version this build does not know.
    #[error("unsupported signature format `{0}` (expected `{FORMAT_VERSION}`)")]
    UnsupportedVersion(String),
    /// Key generation was asked to write inside a git working tree.
    #[error("refusing to write a private key inside the git repository at {}", .0.display())]
    InsideGitRepo(PathBuf),
    /// Key generation was asked to overwrite an existing file.
    #[error("refusing to overwrite existing file {}", .0.display())]
    AlreadyExists(PathBuf),
    /// The folder that should hold the key does not exist.
    #[error("output folder does not exist: {}", .0.display())]
    MissingFolder(PathBuf),
}

/// Result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// A freshly generated update key pair, encoded as base64.
///
/// The private half never leaves memory in normal use; [`keygen`] writes it to
/// a file outside the repository. `Debug` prints the private key redacted.
pub struct KeyPair {
    private_key_b64: String,
    public_key_b64: String,
}

impl KeyPair {
    /// The base64-encoded 32-byte Ed25519 private key. Never log or commit this.
    pub fn private_key(&self) -> &str {
        &self.private_key_b64
    }

    /// The base64-encoded 32-byte Ed25519 public key that ships with the app.
    pub fn public_key(&self) -> &str {
        &self.public_key_b64
    }
}

impl fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyPair")
            .field("public_key_b64", &self.public_key_b64)
            .field("private_key_b64", &"<redacted>")
            .finish()
    }
}

/// Generates a new Ed25519 key pair in memory, encoded as base64.
pub fn generate_keypair() -> KeyPair {
    let signing_key = SigningKey::generate(&mut rand_core::OsRng);
    KeyPair {
        private_key_b64: encode_private_key(&signing_key),
        public_key_b64: encode_public_key(&signing_key.verifying_key()),
    }
}

/// Encodes a private key as base64.
pub fn encode_private_key(key: &SigningKey) -> String {
    BASE64.encode(key.as_bytes())
}

/// Encodes a public key as base64.
pub fn encode_public_key(key: &VerifyingKey) -> String {
    BASE64.encode(key.as_bytes())
}

/// Decodes a base64 private key.
pub fn decode_private_key(private_key_b64: &str) -> Result<SigningKey> {
    let bytes = BASE64
        .decode(private_key_b64.trim())
        .map_err(|e| Error::InvalidKey(format!("not valid base64: {e}")))?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|bytes: Vec<u8>| {
        Error::InvalidKey(format!("expected 32 bytes, got {}", bytes.len()))
    })?;
    Ok(SigningKey::from_bytes(&bytes))
}

/// Decodes a base64 public key.
pub fn decode_public_key(public_key_b64: &str) -> Result<VerifyingKey> {
    let bytes = BASE64
        .decode(public_key_b64.trim())
        .map_err(|e| Error::InvalidKey(format!("not valid base64: {e}")))?;
    let bytes: [u8; 32] = bytes.try_into().map_err(|bytes: Vec<u8>| {
        Error::InvalidKey(format!("expected 32 bytes, got {}", bytes.len()))
    })?;
    VerifyingKey::from_bytes(&bytes).map_err(|e| Error::InvalidKey(e.to_string()))
}

/// Returns the base64 public key that belongs to a base64 private key.
pub fn public_key_of(private_key_b64: &str) -> Result<String> {
    let key = decode_private_key(private_key_b64)?;
    Ok(encode_public_key(&key.verifying_key()))
}

/// Encodes a signature as base64.
pub fn encode_signature(signature: &Signature) -> String {
    BASE64.encode(signature.to_bytes())
}

/// Decodes a base64 signature.
pub fn decode_signature(signature_b64: &str) -> Result<Signature> {
    let bytes = BASE64
        .decode(signature_b64.trim())
        .map_err(|e| Error::InvalidSignature(format!("not valid base64: {e}")))?;
    Signature::from_slice(&bytes).map_err(|e| Error::InvalidSignature(e.to_string()))
}

/// Returns the exact bytes an update signature covers: the format version, a
/// newline, and the SHA-256 digest of `file_bytes`.
pub fn signed_message(file_bytes: &[u8]) -> Vec<u8> {
    let digest = Sha256::digest(file_bytes);
    let mut message = Vec::with_capacity(FORMAT_VERSION.len() + 1 + digest.len());
    message.extend_from_slice(FORMAT_VERSION.as_bytes());
    message.push(b'\n');
    message.extend_from_slice(&digest);
    message
}

/// Signs `file_bytes` with a base64 private key and returns the base64
/// signature.
pub fn sign(private_key_b64: &str, file_bytes: &[u8]) -> Result<String> {
    let key = decode_private_key(private_key_b64)?;
    let signature = key.sign(&signed_message(file_bytes));
    Ok(encode_signature(&signature))
}

/// Verifies a base64 signature over `file_bytes` with a base64 public key.
///
/// Returns `false` for malformed keys, malformed signatures, or a mismatch.
pub fn verify(public_key_b64: &str, file_bytes: &[u8], signature_b64: &str) -> bool {
    let Ok(key) = decode_public_key(public_key_b64) else {
        return false;
    };
    let Ok(signature) = decode_signature(signature_b64) else {
        return false;
    };
    key.verify_strict(&signed_message(file_bytes), &signature)
        .is_ok()
}

/// Formats a signature as the one-line contents of a `.sig` file.
pub fn signature_file_contents(signature_b64: &str) -> Result<String> {
    let signature = decode_signature(signature_b64)?;
    Ok(format!(
        "{FORMAT_VERSION} {}\n",
        encode_signature(&signature)
    ))
}

/// Parses the contents of a `.sig` file and returns the base64 signature.
///
/// Fails if the format version is not [`FORMAT_VERSION`] or the line is
/// otherwise malformed.
pub fn parse_signature_file(contents: &str) -> Result<String> {
    let line = contents.trim();
    let Some((version, signature)) = line.split_once(' ') else {
        return Err(Error::InvalidSignatureFile(
            "expected `castlight-update-v1 <base64 signature>`".to_owned(),
        ));
    };
    if version != FORMAT_VERSION {
        return Err(Error::UnsupportedVersion(version.to_owned()));
    }
    let signature = signature.trim();
    if signature.is_empty() || signature.split_whitespace().count() != 1 {
        return Err(Error::InvalidSignatureFile(
            "expected exactly one signature token".to_owned(),
        ));
    }
    decode_signature(signature)?;
    Ok(signature.to_owned())
}

/// Verifies the contents of a `.sig` file against `file_bytes`.
///
/// Returns `false` for malformed signature files or a mismatch.
pub fn verify_signature_file(public_key_b64: &str, file_bytes: &[u8], contents: &str) -> bool {
    match parse_signature_file(contents) {
        Ok(signature) => verify(public_key_b64, file_bytes, &signature),
        Err(_) => false,
    }
}

/// Returns `<file>.sig` for a release file.
pub fn signature_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(format!(".{SIGNATURE_EXTENSION}"));
    PathBuf::from(name)
}

/// Writes a fresh private key to `out_path` and returns the public key.
///
/// Refuses to overwrite an existing file, and refuses any path inside a git
/// working tree so a key cannot be committed by accident. The key is written
/// with owner-only permissions where the platform supports them.
pub fn keygen(out_path: &Path) -> Result<String> {
    if out_path.exists() {
        return Err(Error::AlreadyExists(out_path.to_path_buf()));
    }

    let parent = match out_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let parent = match parent.canonicalize() {
        Ok(parent) => parent,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::MissingFolder(parent));
        }
        Err(e) => return Err(Error::Io(e)),
    };
    if let Some(root) = git_root(&parent) {
        return Err(Error::InsideGitRepo(root));
    }

    let pair = generate_keypair();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(out_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::AlreadyExists(out_path.to_path_buf())
        } else {
            Error::Io(e)
        }
    })?;
    file.write_all(pair.private_key().as_bytes())?;
    file.write_all(b"\n")?;
    Ok(pair.public_key().to_owned())
}

/// Returns the root of the git working tree containing `start`, if any.
fn git_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}
