# sprinklrs

[![CI](https://github.com/Krazy998/sprinklrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Krazy998/sprinklrs/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Krazy998/sprinklrs)](https://github.com/Krazy998/sprinklrs/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-emerald.svg)](LICENSE)

An ultra-lightweight, fail-safe sprinkler controller written in pure Rust for **Raspberry Pi (OSPi)**—built as a modern, single-binary replacement for OpenSprinkler Firmware with zero runtime dependencies.

![sprinklrs Dashboard](docs/images/dashboard.jpg)

---

## Key Features

- **Single ARM64 / ARMv7 binary** — Bundled SQLite (WAL mode), pure-Rust HTTPS (`rustls`/`rcgen`/`ring`), DST-aware timezones (`jiff`), and an embedded offline-first Svelte 5 + Tailwind PWA with **Dark & Light themes**.
- **OSPi 74HC595 hardware & fail-safes** — Supports 1–9 chained boards (8–72 stations, live resizable), 15 µs shift timing with 10 s EMI refresh, rising-edge solenoid stagger (prevents 24VAC transformer brownouts), `Drop`/signal fail-safe pulling `OE=HIGH`, hard per-zone max-runtime fuses, dedicated **Master Valve / Pump Start** indicators, and a `--dry-run` simulator.
- **Flexible irrigation scheduling** — Weekly, interval, odd/even, and NOAA sunrise/sunset schedules; multiple start times & intra-day repeats (germination mode); cycle-and-soak; watering blackout windows; global manual water scale (`10%–200%`); master valve lead/lag offsets; sequential & concurrent groups; ad-hoc run-once sequences; 1-click yard **Walk-Test**; and persistent standby / rain delay across reboots.
- **Predictive smart weather (Open-Meteo, free / no API key)** — FAO-56 ETo watering scaling, **past-48h rainfall credit** with clear skip visibility, pre-rain forecast skip, freeze/wind/heatwave guards, and a 7-day local-timezone schedule preview.
- **GPIO sensors & analytics** — Debounced rain & soil sensors, interrupt-driven pulse flow meter (configurable pulses/L, idle leak alarm, burst shutoff, and per-zone expected flow anomaly detection), local-TZ runtime & water cost charts, zone run history, and CSV export.
- **Native Home Assistant integration** — MQTT Auto-Discovery (auth + TLS) exposing `valve`, `switch`, `button`, `number`, `sensor` (including **Water / Energy Dashboard** `total_increasing` liters), `binary_sensor`, and `update` entities—plus a HACS-installable zero-config Lovelace card ([Krazy998/sprinklrs-card](https://github.com/Krazy998/sprinklrs-card)).
- **Security & verified auto-updates** — Argon2id `HttpOnly` session auth, in-app password rotation + `--reset-admin` recovery, optional HTTPS (self-signed or custom PEM), JSON config backup/restore, and signed GitHub Releases verified via **SHA-256 + Ed25519** (`ring`) with an inline **What's New** changelog, idle-valve deferral, and versioned rollback.

---

## Screenshots

### 7-Day Weather-Adjusted Schedule Preview
*FAO-56 ETo scaling, 48-hour rainfall credit, and transparent skip reasons before runs happen:*

![7-Day Weather-Adjusted Schedule Preview](docs/images/preview-7day.png)

### Water & Runtime Analytics
*Local-timezone daily runtime charts, per-zone breakdown, water cost estimation, run history, and CSV export:*

![Water & Runtime Analytics](docs/images/analytics.jpg)

---

## Installation (Raspberry Pi + OSPi)

### Prerequisites
- **Hardware:** Raspberry Pi 4 (or Pi 3 / 5) with an OpenSprinkler Pi (OSPi) 74HC595 board (+ optional chained 8/16-station expansion boards).
- **OS:** Raspberry Pi OS Lite 64-bit (`aarch64`, recommended) or 32-bit (`armv7l`).

### One-Line Interactive Install

```bash
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```

The interactive TUI installer automatically:
1. Detects your Pi architecture (`aarch64` or `armv7l`) and checks for `/dev/gpiomem`.
2. Detects any existing **OpenSprinkler Firmware** installation (offering to safely stop, back up `nvm.dat`, and disable/remove it so GPIO pins `22/27/4/17` and port `8080` don't clash).
3. Downloads the latest signed release binary and verifies its **SHA-256** checksum and **Ed25519** signature.
4. Creates a hardened, non-root `sprinkler` system user (with `gpio` group access, `ProtectSystem=strict`, `NoNewPrivileges=true`, `MemoryMax=128M`, and a 30 s systemd watchdog) and starts `sprinklrs.service`.

### First-Run Setup
1. Open `http://<raspberry-pi-ip>:8080` in your browser (or install it as a PWA on your phone).
2. Create your administrator password on the first-run setup screen.
3. Open **Settings** to configure:
   - **OSPi Expansion Boards** (`8–72` stations), zone names/categories, any **Master Valve** or **Pump Start** station, and **Max Fuse (s)** limits.
   - **Weather & Timezone** — enter your latitude/longitude, confirm timezone (`Auto` tracks your Pi's OS timezone with DST), and enable **Smart Weather ETo Scaling** (disabled by default until you enter your location).
   - *(Optional)* **GPIO Sensors & Pulse Flow Meter**, **HTTPS / TLS**, and **Home Assistant MQTT Auto-Discovery**.
4. Open the **System** tab to inspect live OSPi 74HC595 GPIO pins, shift-register bitmasks, Pi telemetry, activity logs, and **Software Updates**.

### Common Operations

```bash
# View live status & logs
sudo systemctl status sprinklrs
sudo journalctl -u sprinklrs -f

# Reset forgotten admin password (returns Web UI to first-run setup)
sudo systemctl stop sprinklrs \
  && sudo -u sprinkler /opt/sprinklrs/sprinklrs --data-dir /var/lib/sprinklrs --reset-admin \
  && sudo systemctl start sprinklrs

# Re-run the interactive manager to update, inspect status, or uninstall cleanly
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```

See the full **[Installation Guide](docs/INSTALL.md)** for advanced options, manual systemd configuration, and private-fork settings.

---

## Home Assistant Integration

`sprinklrs` integrates natively with Home Assistant via **MQTT Auto-Discovery** (no custom HACS backend required) and has a dedicated HACS-compatible zero-config Lovelace card at **[Krazy998/sprinklrs-card](https://github.com/Krazy998/sprinklrs-card)**.

<p align="left">
  <img src="docs/images/ha-card.png" alt="sprinklrs Home Assistant Lovelace Card" width="520" />
</p>

### 1. Connect via MQTT Auto-Discovery
1. Make sure the **MQTT** integration (e.g., Mosquitto broker) is enabled in Home Assistant.
2. In the `sprinklrs` Web UI, go to **Settings → Home Assistant MQTT Auto-Discovery**.
3. Enable MQTT, enter your broker host/port (plus username/password and optional TLS/CA cert), and click **Save MQTT Settings**.
4. A **`sprinklrs Irrigation Controller`** device appears automatically under **Settings → Devices & Services → MQTT** with all enabled zone `valve` entities, `switch`, `button`, `number`, `sensor` (including **Total Water Metered** with `device_class: water` & `state_class: total_increasing` for the HA **Energy / Water Dashboard**), `binary_sensor`, and `update` entities.

### 2. Install the Zero-Config Lovelace Card via HACS

[![Open your Home Assistant instance and open a repository inside the Home Assistant Community Store.](https://my.home-assistant.io/badges/hacs_repository.svg)](https://my.home-assistant.io/redirect/hacs_repository/?owner=Krazy998&repository=sprinklrs-card&category=plugin)

1. Click **Open in HACS** above (or in HACS go to **⋮ → Custom repositories**, add `https://github.com/Krazy998/sprinklrs-card` as category **Dashboard**).
2. Download **sprinklrs Irrigation Controller Card** and refresh your browser (`Ctrl+Shift+R`).
3. Edit any dashboard → **Add Card** → search for **sprinklrs Irrigation Controller** (automatically discovers your `sprinklrs` device—no YAML needed), or paste:

```yaml
type: custom:sprinklrs-card
title: Sprinklers
columns: 2
```

See [docs/HOME_ASSISTANT.md](docs/HOME_ASSISTANT.md) for the complete auto-discovered entity reference, manual card install fallback, and Water Dashboard setup.

---

## Hardware Safety Notice

`sprinklrs` drives 24VAC irrigation solenoids via OSPi shift-register hardware. While the controller includes multiple layers of protection (hardware `Drop` / signal shutdown, per-zone max-runtime fuses, solenoid stagger, and optional flow burst shutoffs), always verify your wiring and zone mapping with `--dry-run` or **Walk-Test** under supervision before leaving schedules unattended. This software is provided under the [MIT License](LICENSE) "as is", without warranty.

---

## Documentation & Community

- [Raspberry Pi Installation Guide](docs/INSTALL.md)
- [Hardware & Fail-Safe Design](docs/HARDWARE.md)
- [Home Assistant MQTT & Lovelace Card](docs/HOME_ASSISTANT.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Release Signing & Verified Auto-Updater](docs/RELEASE_SIGNING.md)
- [Contributing & Local Dry-Run Development](CONTRIBUTING.md) · [Security Policy](SECURITY.md)
