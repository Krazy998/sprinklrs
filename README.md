# sprinklrs

Ultra-lightweight Rust sprinkler controller for Raspberry Pi 4 (OSPi), built as a modern, fail-safe replacement for OpenSprinkler Firmware.

## Highlights

- **Single ARM64 / ARMv7 binary** — zero runtime dependencies (bundled SQLite in WAL mode, pure-Rust TLS via `rustls`, embedded Svelte + Tailwind PWA via `rust-embed`).
- **OSPi 74HC595 hardware driver** — supports main board + chained expansion boards, rising-edge solenoid stagger to prevent 24VAC transformer brownouts, `Drop`/signal fail-safe pulling `OE=HIGH` and zeroing outputs, hard per-zone max-runtime fuses, and a Dry-Run simulator mode.
- **Core irrigation engine** — weekly / interval / odd-even / sunrise-sunset schedules, cycle-and-soak, master valve offsets, sequential & concurrent groups, manual quick-run, queue pause/skip, rain delay, debounced rain/soil sensors, and interrupt-driven pulse flow sensing with leak/burst cutoff.
- **Predictive smart weather** — free Open-Meteo local ETo scaling, pre-rain forecast skip, wind/freeze/heatwave guards.
- **Native Home Assistant integration** — MQTT Auto-Discovery (`valve`, `switch`, `button`, `number`, `sensor`, `binary_sensor`, `update`) + LWT availability.
- **Signed GitHub-only auto-updater** — SHA-256 + Ed25519 signature verification against a baked-in public key, idle-valve restart deferral, atomic binary swap & rollback.

## Workspace Layout

```text
sprinklrs/
├── crates/
│   ├── core/       # Domain models, scheduler, safety fuses, weather ETo engine, SQLite WAL store
│   ├── hardware/   # OSPi 74HC595 driver, Dry-Run simulator, sensor abstractions
│   ├── updater/    # GitHub Releases poller, SHA-256 + Ed25519 verifier, atomic swap/rollback
│   └── server/     # `sprinklrs` binary: CLI, Axum HTTP+WS API, embedded PWA, MQTT bridge
├── web/            # Offline-first Svelte 5 + Vite + Tailwind CSS PWA
├── deploy/systemd/ # Hardened non-root `sprinkler` systemd service + watchdog
├── scripts/        # Release signing helper
└── docs/           # Architecture, hardware safety, Home Assistant MQTT, release signing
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
