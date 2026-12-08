# Architecture

`sprinklrs` is organized as a pure-Rust Cargo workspace compiled into a single statically self-contained binary (`sprinklrs`) targeting Raspberry Pi 4 (`aarch64-unknown-linux-gnu` and `armv7-unknown-linux-gnueabihf`).

## Crate Boundaries

```mermaid
flowchart TD
    web["web/ (Svelte 5 + Tailwind PWA)"] -->|rust-embed| server["crates/server (sprinklrs binary)"]
    server --> core["crates/core (Scheduler, Weather, Safety, SQLite WAL)"]
    server --> hardware["crates/hardware (OSPi 74HC595 + Dry-Run + Sensors)"]
    server --> updater["crates/updater (GitHub Releases + Ed25519 + Swap)"]
    hardware --> core
```

### `crates/core` (`sprinklrs-core`)
- **Pure domain logic** with no GPIO or HTTP dependencies so every scheduling, multi-start/repeat, blackout window, cycle-and-soak, weather scaling, past-48h rain credit, and safety fuse/flow-anomaly rule is exhaustively unit-testable on any host.
- **DST-aware time handling** powered by `jiff` (with bundled IANA tzdb), supporting automatic host timezone tracking or explicit IANA zone selection for scheduling, NOAA solar triggers, Open-Meteo local calendar alignment, and local-timezone analytics bucketing.
- **SQLite (WAL mode)** via `rusqlite` (`bundled` feature) with `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000`, idempotent `ensure_column()` migrations, persisted standby/rain-delay runtime state, and a rolling 500-entry controller activity log (`event_log`).
- **Hard per-zone safety fuse (`RuntimeFuseGuard`) & flow anomaly detection** operate independently from schedule state, tripping shutoff on max-runtime breach or burst flow and raising alerts on idle leaks or sustained low/high per-zone flow deviations.

### `crates/hardware` (`sprinklrs-hardware`)
- **`ValveDriver` trait** decouples the engine from physical GPIO so the exact same daemon runs in `--dry-run` simulator mode or against live OSPi 74HC595 hardware (1–9 boards / 8–72 stations, live resizable).
- **OSPi shift timing & EMI resilience**: 15 µs DATA/CLOCK and 20 µs LATCH delays, full 72-bit chain flush, resting-HIGH latch, rising-edge solenoid stagger (150 ms default), and 10 s periodic register refresh.
- **Hot-reloadable GPIO sensors**: debounced rain & soil inputs and interrupt-driven pulse flow meter with configurable `pulses/L` calibration.
- **Multi-layered fail-safe**: `Drop` pulls `OE=HIGH` and shifts out zeros; `[profile.release]` retains `panic = "unwind"`; graceful `SIGTERM`/`SIGINT` triggers `emergency_all_off()`; systemd watchdog restarts hung processes.

### `crates/updater` (`sprinklrs-updater`)
- Polls `Krazy998/sprinklrs` GitHub Releases (with optional `SPRINKLRS_GITHUB_TOKEN` support for private forks or higher API rate limits) and caches structured release notes for the in-app **What's New** drawer.
- Verifies SHA-256 and Ed25519 signature via `aws-lc-rs` against `RELEASE_PUBLIC_KEY_HEX` baked into the binary at compile time.
- Refuses to swap or restart while any valve is active (`DeferredValvesActive`), stages alongside the running binary (with `EXDEV` fallback), retains `.prev` + `.prev.version` metadata for versioned rollback, and triggers clean systemd restart (`NOTIFY_SOCKET`).

### `crates/server` (`sprinklrs-server` -> `sprinklrs`)
- Single binary entrypoint combining:
  - Axum HTTP / pure-Rust HTTPS (`tokio-rustls` + `rcgen` self-signed or custom PEM) API + `ws://`/`wss://` WebSocket live snapshot stream
  - Embedded Svelte 5 PWA (`rust-embed` from `web/dist`)
  - Argon2id `HttpOnly` session cookie authentication (`; Secure` when HTTPS active), in-app password rotation, and `--reset-admin` CLI recovery
  - Home Assistant MQTT Auto-Discovery bridge with patched `rustls 0.23` TLS tunnel and LWT availability
  - Scheduler tick loop, hourly Open-Meteo sync, and hardware safety watchdog
