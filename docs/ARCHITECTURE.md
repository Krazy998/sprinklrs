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
- **Pure domain logic** with no GPIO or HTTP dependencies so every scheduling, cycle-and-soak, weather scaling, and safety fuse rule is exhaustively unit-testable on any host.
- **SQLite (WAL mode)** via `rusqlite` (`bundled` feature) with `synchronous = NORMAL`, `foreign_keys = ON`, and `busy_timeout = 5000` for crash-resilient persistence and minimal SD card wear.
- **Hard per-zone safety fuse (`RuntimeFuseGuard`)** operates independently from schedule state and immediately trips shutoff if any valve remains energized past its configured maximum runtime.

### `crates/hardware` (`sprinklrs-hardware`)
- **`ValveDriver` trait** decouples the engine from physical GPIO so the exact same daemon runs in `--dry-run` simulator mode or against live OSPi 74HC595 hardware.
- **Rising-edge solenoid stagger** drops closing valves immediately and sequences newly opening valves one-by-one (default 150ms spacing) to avoid 24VAC PSU brownouts.
- **Multi-layered fail-safe**: `Drop` pulls `OE=HIGH` and shifts out zeros; `[profile.release]` retains `panic = "unwind"`; graceful `SIGTERM`/`SIGINT` triggers `emergency_all_off()`; systemd watchdog restarts hung processes.

### `crates/updater` (`sprinklrs-updater`)
- Polls `Krazy998/sprinklrs` GitHub Releases (supporting a read-only fine-grained PAT while the repo is private).
- Verifies SHA-256 and Ed25519 signature against `RELEASE_PUBLIC_KEY_HEX` baked into the binary at compile time.
- Refuses to swap or restart while any valve is active (`DeferredValvesActive`), and retains `.prev` backup for atomic rollback.

### `crates/server` (`sprinklrs-server` -> `sprinklrs`)
- Single binary entrypoint combining:
  - Axum HTTP API + WebSocket live event stream
  - Embedded Svelte 5 PWA (`rust-embed` from `web/dist`)
  - Argon2id session & bearer token authentication (planned)
  - Home Assistant MQTT Auto-Discovery bridge with LWT availability
  - Scheduler tick loop + hardware safety watchdog
