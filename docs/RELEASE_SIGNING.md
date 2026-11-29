# Release Signing & Private Repo Auto-Updater

`sprinklrs` only accepts updates published to GitHub Releases on `Krazy998/sprinklrs` that pass **both** SHA-256 checksum and Ed25519 signature verification against the public key baked into `crates/updater/src/lib.rs`.

## 1. Generate an Ed25519 Release Signing Keypair (One-Time)

Run locally (requires Python `cryptography`):

```bash
python3 - <<'EOF'
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives import serialization

priv = Ed25519PrivateKey.generate()
priv_hex = priv.private_bytes(
    serialization.Encoding.Raw,
    serialization.PrivateFormat.Raw,
    serialization.NoEncryption(),
).hex()
pub_hex = priv.public_key().public_bytes(
    serialization.Encoding.Raw,
    serialization.PublicFormat.Raw,
).hex()

print("PRIVATE KEY (store ONLY in GitHub Secret RELEASE_SIGNING_KEY_HEX + password manager):")
print(priv_hex)
print("\nPUBLIC KEY (commit in crates/updater/src/lib.rs RELEASE_PUBLIC_KEY_HEX):")
print(pub_hex)
EOF
```

1. **Private key**: Save it in your password manager and add it to GitHub at
   `Settings -> Secrets and variables -> Actions -> New repository secret`:
   - Name: `RELEASE_SIGNING_KEY_HEX`
   - Value: `<64-char hex private key>`
2. **Public key**: Paste the 64-char hex public key into `RELEASE_PUBLIC_KEY_HEX` in `crates/updater/src/lib.rs` and commit.

## 2. Fine-Grained Read-Only GitHub PAT (While Repo Is Private)

While `Krazy998/sprinklrs` is private, the Raspberry Pi updater needs a read-only token to query Releases:

1. Go to GitHub `Settings -> Developer settings -> Personal access tokens -> Fine-grained tokens`.
2. Scope to **Only select repositories**: `Krazy998/sprinklrs`.
3. Repository permissions: **Contents: Read-only** (no other permissions needed).
4. Place on the Pi in `/etc/sprinklrs/env` (`chmod 600`, owned by `sprinkler:sprinkler`):
   ```env
   SPRINKLRS_GITHUB_TOKEN=github_pat_...
   ```

Once the repo is made public, you can remove `SPRINKLRS_GITHUB_TOKEN`.

## 3. Cutting a Release

```bash
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

GitHub Actions (`.github/workflows/release.yml`) will automatically build the embedded frontend, cross-compile `aarch64` and `armv7` binaries, compute `.sha256` and Ed25519 `.sig` files, and publish the GitHub Release.
