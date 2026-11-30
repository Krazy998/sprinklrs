# Release Signing & Verified Auto-Updater

`sprinklrs` only accepts updates published to GitHub Releases on `Krazy998/sprinklrs` that pass **both** SHA-256 checksum and Ed25519 signature verification (`ring`) against the public key baked into [crates/updater/src/lib.rs](../crates/updater/src/lib.rs).

## 1. Generate an Ed25519 Release Signing Keypair (Fork / Maintainer Setup)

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
print("\nPUBLIC KEY (commit in crates/updater/src/lib.rs and deploy/install.sh):")
print(pub_hex)
EOF
```

1. **Private key**: Save it in your password manager and add it to GitHub at
   `Settings -> Secrets and variables -> Actions -> New repository secret` (or a protected `release` Environment):
   - Name: `RELEASE_SIGNING_KEY_HEX`
   - Value: `<64-char hex private key>`
2. **Public key**: Paste the 64-char hex public key into `RELEASE_PUBLIC_KEY_HEX` in [crates/updater/src/lib.rs](../crates/updater/src/lib.rs) and [deploy/install.sh](../deploy/install.sh), then commit.

## 2. Cutting a Release

```bash
git tag -a v0.2.0 -m "Release v0.2.0"
git push origin v0.2.0
```

GitHub Actions ([.github/workflows/release.yml](../.github/workflows/release.yml)) will automatically:
1. Build the embedded Svelte 5 + Tailwind v4 PWA bundle.
2. Cross-compile `aarch64-unknown-linux-gnu` and `armv7-unknown-linux-gnueabihf` release binaries.
3. Compute `.sha256` checksums and Ed25519 `.sig` signatures via [scripts/sign_release.py](../scripts/sign_release.py).
4. Generate categorized Markdown release notes from conventional commits via [scripts/generate_release_notes.py](../scripts/generate_release_notes.py) (which also render inside **System → Software Updates → What's New**).
5. Publish the GitHub Release.

## 3. Optional GitHub Token (Private Forks / Shared NAT Rate Limits)

No token is needed for public releases (`sprinklrs` checks at most once every 6 hours, well within GitHub's 60 req/hr unauthenticated limit).

If you run a **private fork** or share an outbound IP that hits GitHub's unauthenticated API rate limit, you can optionally set a read-only token in `/etc/sprinklrs/env` (`chmod 640`, `root:sprinkler`):

```env
SPRINKLRS_GITHUB_TOKEN=github_pat_...
```
