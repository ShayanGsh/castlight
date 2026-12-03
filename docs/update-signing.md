# Signing Castlight updates

Every release ships `Castlight-Setup-<version>.exe.sig` next to the setup.
The app only installs an update whose signature verifies against the public key
committed in [`crates/castlight-sign/update-public-key.txt`](../crates/castlight-sign/update-public-key.txt).

The signature covers `castlight-update-v1\n` followed by the SHA-256 of the
setup file, so the format is versioned. A `.sig` file is one line:

```text
castlight-update-v1 <base64 Ed25519 signature>
```

You only do the steps below once, when creating or rotating the key. After
that, tagged releases sign automatically in CI.

## 1. Generate a key pair

Run this on a machine you trust, from a checkout (the key itself is written
outside the repository):

```powershell
cargo run -p castlight-sign -- keygen --out $env:USERPROFILE\castlight-update-key.txt
```

The tool refuses to overwrite an existing file and refuses to write anywhere
inside a git repository. It prints the public key and the two next steps.

The private key is the base64 text inside that file. Never commit it, paste it
into an issue, or send it in chat.

## 2. Commit the public key

Replace the `PLACEHOLDER` line in `crates/castlight-sign/update-public-key.txt`
with the printed public key and commit it. Tagged releases fail while the file
still says `PLACEHOLDER`.

## 3. Upload the private key as a repository secret

```powershell
Get-Content "$env:USERPROFILE\castlight-update-key.txt" -Raw | gh secret set CASTLIGHT_UPDATE_KEY --repo ShayanGsh/castlight
```

Then back the key file up somewhere safe (password manager or offline media).
Losing it means no future release can be signed for existing installs until
you rotate the key.

## What CI does

On a `v*` tag, CI signs the setup, writes the `.sig`, verifies it with the
committed public key, and only then builds `SHA256SUMS.txt` and the build
attestation (both include the `.sig`). A missing `CASTLIGHT_UPDATE_KEY` fails
the tag build; a `workflow_dispatch` run skips signing with a warning so dry
runs still work.

Publishing runs in two stages. The `verify` job (formatting, clippy, tests and
the version check) must pass first. The `build` job then compiles the app, CLI
and setup with read-only credentials, and a separate `publish` job — the only
one with `contents: write`, `id-token: write`, `attestations: write` and
`CASTLIGHT_UPDATE_KEY` — downloads those artifacts, compiles the signing tool
from its own checkout (never from a `build` artifact, so a tampered build
cannot hand the key to a swapped binary), signs, verifies, checksums, attests
and creates the draft release. Re-running a tag build reuses an existing draft
and clobbers its assets.

## If the key leaks

1. Generate a new key pair and commit the new public key.
2. Replace the `CASTLIGHT_UPDATE_KEY` secret with the new private key.
3. Cut a new app release immediately. Installs only learn the new public key
   by updating, so until they do they keep trusting the old key — and would
   still accept a setup signed with the leaked key.
