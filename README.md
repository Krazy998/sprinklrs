# sprinklrs

Ultra-lightweight Rust sprinkler controller for Raspberry Pi 4 (OSPi), built as a modern, fail-safe replacement for OpenSprinkler Firmware.

## Highlights

- **Single ARM64 / ARMv7 binary** — zero runtime dependencies (bundled SQLite in WAL mode, pure-Rust TLS via `rustls`/`rcgen`/`ring`, `jiff` DST-aware timezone handling, embedded Svelte 5 + Tailwind v4 PWA via `rust-embed`).
- **OSPi 74HC595 hardware driver** — supports 1–9 chained boards (8–72 stations, live resizable), 15 µs setup/hold shift timing with 10 s EMI refresh, rising-edge solenoid stagger to prevent 24VAC transformer brownouts, `Drop`/signal fail-safe pulling `OE=HIGH`, hard per-zone max-runtime fuses, and a Dry-Run simulator mode.
- **Full irrigation scheduler** — weekly / interval / odd-even / sunrise-sunset schedules, multiple start times & intra-day repeats (germination mode), cycle-and-soak, watering blackout windows (council restrictions), global manual water scale (`10%–200%`), master valve lead/lag offsets, sequential & concurrent groups, custom run-once sequences, 1-click yard walk-test, persistent standby/rain-delay across reboots, debounced rain/soil sensors, and interrupt-driven pulse flow sensing (configurable pulses/L, idle leak, burst cutoff, and per-zone expected flow anomaly detection).
- **Predictive smart weather** — free Open-Meteo FAO-56 ETo scaling, **past 48 h rainfall credit (`past_days=2`)** with clear skip reasons, pre-rain forecast skip, wind/freeze/heatwave guards, and 7-day local-timezone preview.
- **Security & Operations** — Argon2id `HttpOnly` session cookies, in-app password change + `--reset-admin` CLI recovery, optional HTTPS (auto-generated persistent self-signed ECDSA cert or custom PEM upload), one-click JSON config backup & restore, local-TZ analytics with run history, CSV export & water cost estimator, and live activity log.
- **Native Home Assistant integration** — MQTT Auto-Discovery (username/password + TLS) with `valve`, `switch`, `button`, `number`, `sensor` (including **Energy / Water Dashboard** `total_increasing` liters), `binary_sensor`, and `update` entities + zero-config custom Lovelace card ([homeassistant/sprinklrs-card.js](homeassistant/sprinklrs-card.js)).
- **Signed GitHub-only auto-updater** — SHA-256 + Ed25519 signature verification (`ring`) against a baked-in public key, idle-valve restart deferral, EXDEV-safe atomic binary swap, automatic systemd restart, and `.prev` rollback.

## Workspace Layout

```text
sprinklrs/
├── crates/
│   ├── core/       # Domain models, scheduler, safety fuses, weather ETo engine, SQLite WAL store
│   ├── hardware/   # OSPi 74HC595 driver, Dry-Run simulator, debounced & pulse flow sensors
│   ├── updater/    # GitHub Releases poller, SHA-256 + Ed25519 (ring) verifier, atomic swap/rollback
│   └── server/     # `sprinklrs` binary: CLI, Axum HTTP/HTTPS+WS API, embedded PWA, MQTT bridge
├── web/            # Offline-first Svelte 5 + Vite + Tailwind CSS PWA
├── homeassistant/  # Zero-config custom Lovelace card (`sprinklrs-card.js`)
├── deploy/         # Interactive TUI installer + hardened non-root systemd service & watchdog
├── scripts/        # Ed25519 release signing helper
└── docs/           # Install guide, architecture, hardware safety, Home Assistant MQTT, release signing
```

## Raspberry Pi 4 One-Line Install

See the full **[Raspberry Pi Installation Guide](docs/INSTALL.md)** (includes private-repo PAT instructions, OpenSprinkler conflict guard, and non-root hardening details):

```bash
# Once public (for private repo with PAT, see docs/INSTALL.md):
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```

## Quick Start (Local Dry-Run)

```bash
# 1. Build the embedded frontend
npm --prefix web install
npm --prefix web run build

# 2. Run tests & lint
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 3. Launch in Dry-Run simulator mode (no GPIO hardware needed)
cargo run --bin sprinklrs -- --dry-run --bind 127.0.0.1:8080
```

## Documentation

- [Raspberry Pi 4 Installation Guide](docs/INSTALL.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Hardware & Fail-Safe Design](docs/HARDWARE.md)
- [Home Assistant MQTT Auto-Discovery](docs/HOME_ASSISTANT.md)
- [Release Signing & Private Repo Auto-Updater](docs/RELEASE_SIGNING.md)
