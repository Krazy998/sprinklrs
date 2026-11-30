# Contributing to `sprinklrs`

Contributions, bug reports, hardware feedback, and pull requests are welcome!

## Workspace Layout

```text
sprinklrs/
├── crates/
│   ├── core/       # Domain models, scheduler, safety fuses, weather ETo engine, SQLite WAL store
│   ├── hardware/   # OSPi 74HC595 driver, Dry-Run simulator, debounced & pulse flow sensors
│   ├── updater/    # GitHub Releases poller, SHA-256 + Ed25519 (ring) verifier, atomic swap/rollback
│   └── server/     # `sprinklrs` binary: CLI, Axum HTTP/HTTPS+WS API, embedded PWA, MQTT bridge
├── web/            # Offline-first Svelte 5 + Vite + Tailwind CSS PWA (Dark & Light themes)
├── homeassistant/  # Zero-config custom Lovelace card (`sprinklrs-card.js`)
├── deploy/         # Interactive TUI installer + hardened non-root systemd service & watchdog
├── scripts/        # Ed25519 release signing & automated GitHub Release notes generator
└── docs/           # Install guide, architecture, hardware safety, Home Assistant MQTT, screenshots
```

## Local Development (No Raspberry Pi Needed)

You can run the full controller locally with the built-in `--dry-run` hardware simulator (no GPIO access required):

```bash
# 1. Install and build the Svelte 5 + Tailwind v4 frontend
npm --prefix web install
npm --prefix web run check
npm --prefix web run build

# 2. Run Rust formatting, linter, and all unit + API integration tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# 3. Start the controller locally in Dry-Run simulator mode
cargo run --bin sprinklrs -- --dry-run --bind 127.0.0.1:8080
```

## Before Opening a Pull Request

1. Ensure `npm --prefix web run check && npm --prefix web run build` passes cleanly with 0 warnings.
2. Ensure `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked` all pass.
3. If modifying `homeassistant/sprinklrs-card.js`, verify syntax with `node --check homeassistant/sprinklrs-card.js`.
4. If modifying `deploy/install.sh` or `scripts/*.py`, verify syntax with `bash -n deploy/install.sh` and `python3 -m py_compile scripts/*.py`.
5. Use **Conventional Commits** (`feat:`, `feat(ui):`, `fix:`, `security:`, `docs:`, `ci:`, `chore:`), as `scripts/generate_release_notes.py` automatically categorizes commits into GitHub Release notes and the in-app **What's New** drawer.
6. Keep dependencies minimal and `cargo-audit` clean (0 vulnerabilities, 0 unmaintained advisories).
