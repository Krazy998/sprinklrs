# sprinklrs

[![CI](https://github.com/Krazy998/sprinklrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Krazy998/sprinklrs/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Krazy998/sprinklrs)](https://github.com/Krazy998/sprinklrs/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-emerald.svg)](LICENSE)

Ultra-lightweight pure-Rust sprinkler controller for Raspberry Pi (OSPi), built as a modern, fail-safe replacement for OpenSprinkler Firmware.

## Highlights

- **Single ARM64 / ARMv7 binary** — zero runtime dependencies (bundled SQLite in WAL mode, pure-Rust TLS via `rustls`/`rcgen`/`ring`, `jiff` DST-aware timezone handling, embedded Svelte 5 + Tailwind v4 PWA with Dark & Light themes via `rust-embed`).
- **OSPi 74HC595 hardware driver** — supports 1–9 chained boards (8–72 stations, live resizable), 15 µs setup/hold shift timing with 10 s EMI refresh, rising-edge solenoid stagger to prevent 24VAC transformer brownouts, `Drop`/signal fail-safe pulling `OE=HIGH`, hard per-zone max-runtime fuses, dedicated Master Valve / Pump Start status indicators, and a Dry-Run simulator mode.
- **Full irrigation scheduler** — weekly / interval / odd-even / sunrise-sunset schedules, multiple start times & intra-day repeats (germination mode), cycle-and-soak, watering blackout windows (water restrictions), global manual water scale (`10%–200%`), master valve lead/lag offsets, sequential & concurrent groups, custom run-once sequences, 1-click yard walk-test, persistent standby/rain-delay across reboots, debounced rain/soil sensors, and interrupt-driven pulse flow sensing (configurable pulses/L, idle leak, burst cutoff, and per-zone expected flow anomaly detection).
- **Predictive smart weather** — free Open-Meteo FAO-56 ETo scaling (opt-in after entering your coordinates), **past 48 h rainfall credit (`past_days=2`)** with clear skip reasons, pre-rain forecast skip, wind/freeze/heatwave guards, and 7-day local-timezone preview.
- **Security & Operations** — Argon2id `HttpOnly` session cookies, in-app password change + `--reset-admin` CLI recovery, optional HTTPS (auto-generated persistent self-signed ECDSA cert or custom PEM upload), one-click JSON config backup & restore, local-TZ analytics with run history, CSV export & water cost estimator, and live activity log.
- **Native Home Assistant integration** — MQTT Auto-Discovery (username/password + TLS) with `valve`, `switch`, `button`, `number`, `sensor` (including **Energy / Water Dashboard** `total_increasing` liters), `binary_sensor`, and `update` entities + zero-config custom Lovelace card ([homeassistant/sprinklrs-card.js](homeassistant/sprinklrs-card.js)).
- **Signed auto-updater** — SHA-256 + Ed25519 signature verification (`ring`) against a baked-in public key, inline **What's New** changelog viewer, idle-valve restart deferral, EXDEV-safe atomic binary swap, automatic systemd restart, and versioned one-click rollback.

## Raspberry Pi One-Line Install

See the full **[Raspberry Pi Installation Guide](docs/INSTALL.md)** for OpenSprinkler migration/conflict handling, non-root systemd hardening details, and day-2 operations:

```bash
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```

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
└── docs/           # Install guide, architecture, hardware safety, Home Assistant MQTT, release signing
```

## Quick Start (Local Dry-Run)

No Raspberry Pi or GPIO hardware is required to run and explore the full controller locally:

```bash
# 1. Build the embedded frontend
npm --prefix web install
npm --prefix web run build

# 2. Run tests & lint
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

# 3. Launch in Dry-Run simulator mode (no physical valves energized)
cargo run --bin sprinklrs -- --dry-run --bind 127.0.0.1:8080
```

## Hardware Safety Notice

`sprinklrs` drives 24VAC irrigation solenoids via OSPi shift-register hardware. While the controller includes multiple fail-safes (hardware `Drop` / signal shutdown, per-zone max-runtime fuses, solenoid stagger, and optional flow burst cutoffs), always test your wiring and station mapping using `--dry-run` or **Walk-Test** with supervision before leaving schedules unattended. This software is provided under the [MIT License](LICENSE) "as is", without warranty.

## Documentation & Community

- [Raspberry Pi Installation Guide](docs/INSTALL.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Hardware & Fail-Safe Design](docs/HARDWARE.md)
- [Home Assistant MQTT Auto-Discovery](docs/HOME_ASSISTANT.md)
- [Release Signing & Verified Auto-Updater](docs/RELEASE_SIGNING.md)
- [Contributing](CONTRIBUTING.md) · [Security Policy](SECURITY.md)
