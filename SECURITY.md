# Security Policy

## Supported Versions

Security fixes are shipped on the latest `v0.x` release via signed GitHub Releases (`aarch64` and `armv7` ARM binaries with SHA-256 checksums and Ed25519 signatures).

## Reporting a Vulnerability

Because `sprinklrs` controls physical 24VAC irrigation valves on a local network, please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Private Vulnerability Reporting**:

1. Open the **Security** tab of `Krazy998/sprinklrs`.
2. Click **Advisories** → **Report a vulnerability**.
3. Include a clear description of the issue, affected version, reproduction steps, and potential impact.

We will acknowledge reports promptly and coordinate a fix and signed release before public disclosure.

## Security Architecture Highlights

- **Non-root least-privilege runtime:** Runs as system user `sprinkler` with `NoNewPrivileges=true`, `ProtectSystem=strict`, `DevicePolicy=closed`, and only `/dev/gpiomem` + `/dev/gpiochip0` allowed.
- **Authentication & transport:** Argon2id password hashing, `HttpOnly` session cookies (`; Secure` under HTTPS), and TLS via `rustls` + `aws-lc-rs` (with post-quantum TLS key exchange support).
- **Signed updates:** Every release binary is verified with SHA-256 and an embedded Ed25519 public key before atomic swap.
- **Hardware fail-safes:** `Drop` and signal handlers pull `OE=HIGH` and clear shift registers; hard per-zone runtime fuses operate independently of schedules.
