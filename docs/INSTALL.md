# Raspberry Pi 4 Installation Guide

This guide walks through installing **`sprinklrs`** on a Raspberry Pi 4 (with an OpenSprinkler Pi / OSPi board) using the interactive Proxmox-style TUI installer ([deploy/install.sh](../deploy/install.sh)).

## Prerequisites

- **Hardware**: Raspberry Pi 4 (or Pi 3/5) connected to an OSPi 74HC595 board (main 8-station board + optional chained 8/16-station expansion boards).
- **OS**: Raspberry Pi OS Lite 64-bit (`aarch64`, recommended) or 32-bit (`armv7l`).
- **Release published**: Make sure at least one tagged release (e.g. `v0.1.0`) has been built by `.github/workflows/release.yml`.

---

## One-Line Interactive Install

### Option A — While `Krazy998/sprinklrs` Is Private

Create a **Fine-Grained Personal Access Token** in GitHub:
1. GitHub → **Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate new token**
2. **Repository access**: *Only select repositories* → `Krazy998/sprinklrs`
3. **Permissions**: **Contents: Read-only** (no other permissions needed)

Then run on your Raspberry Pi:

```bash
GH_PAT="github_pat_YOUR_TOKEN_HERE"
curl -fsSL -H "Authorization: Bearer ${GH_PAT}" \
  https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh \
  | sudo GH_PAT="${GH_PAT}" bash
```

### Option B — Once the Repository Is Public

```bash
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```

---

## What the Interactive Installer Does

Just like Proxmox Community Scripts, the installer launches an interactive menu (`whiptail`, with an automatic plain-terminal fallback):

1. **Architecture & Hardware Preflight**
   - Automatically detects `aarch64-unknown-linux-gnu` (64-bit Pi OS) or `armv7-unknown-linux-gnueabihf` (32-bit Pi OS).
   - Checks `/dev/gpiomem` (offers Dry-Run Simulator mode if testing on a non-Pi Linux box).
2. **OpenSprinkler Conflict Guard**
   - Automatically scans for active/enabled OpenSprinkler Firmware services (`OpenSprinkler.service`, `/etc/init.d/OpenSprinkler.sh`), running `OpenSprinkler` processes, and install folders.
   - Because OpenSprinkler and `sprinklrs` share the exact same OSPi GPIO pins (`22, 27, 4, 17`) and port `8080`, the installer stops and prompts you to:
     - **Stop, disable, back up `nvm.dat` to `/var/backups/`, and remove OpenSprinkler services** *(Recommended)*
     - **Stop & disable OpenSprinkler auto-start only** (keep files)
     - **Abort** so you can remove OpenSprinkler manually first
3. **Default vs. Advanced Configuration**
   - **Default (Recommended)**: Non-root `sprinkler` user, port `8080`, live OSPi GPIO mode, systemd watchdog enabled.
   - **Advanced**: Customize TCP port, initial expansion board count (`1–9` boards / `8–72` stations), Dry-Run mode, and GitHub auto-updater PAT.
4. **Verified Release Download**
   - Downloads the exact ARM binary + `.sha256` + `.sig` from GitHub Releases.
   - Verifies SHA-256 checksum (and Ed25519 signature against the baked-in public key if `python3-cryptography` is installed).
5. **Hardened Non-Root Setup**
   - Creates system user `sprinkler` (no login shell, no home directory) and adds it to the `gpio` group.
   - Installs the binary to `/opt/sprinklrs/sprinklrs` (owned by `sprinkler:sprinkler` so signed auto-updates can perform atomic binary swaps without root!) and symlinks `/usr/local/bin/sprinklrs`.
   - Stores environment config in `/etc/sprinklrs/env` (`chmod 640`, `root:sprinkler`) and SQLite WAL DB in `/var/lib/sprinklrs/sprinklrs.db` (`chmod 750`).
   - Installs and enables `/etc/systemd/system/sprinklrs.service` with `NoNewPrivileges=true`, `ProtectSystem=strict`, `DevicePolicy=closed`, `DeviceAllow=/dev/gpiomem rw`, `MemoryMax=128M`, and `WatchdogSec=30`.

---

## Post-Install First Steps

1. Open `http://<raspberry-pi-ip>:8080` in your browser (or install it as an offline-first PWA on your phone).
2. Complete the **Create Admin Account** screen (Argon2id hashed password, `HttpOnly` session cookie).
3. Go to **Settings**:
   - Select your **OSPi Expansion Boards** count (`8–72` stations), assign zone categories, configure **Expected L/min** / weather & rain overrides, disable unused zones, and verify **Max Fuse (s)** limits.
   - Set your **Latitude / Longitude**, **Timezone** (`Auto` tracks your Pi's OS timezone with automatic DST), **Recent Rain Skip (48h mm)**, and optional **Watering Blackout Window**, then click **Save Weather Settings**.
   - *(Optional)* Enable physical GPIO sensors (rain, soil, pulse flow meter + `pulses/L` rate) under **GPIO Sensors & Pulse Flow Meter**.
   - *(Optional)* Enable **HTTPS / TLS** (auto-generated self-signed certificate with one-click `.crt` download, or paste/upload your own PEM cert & key).
   - *(Optional)* Configure **Home Assistant MQTT Auto-Discovery** (username, password, TLS) and click **Save MQTT Settings**.
4. Open the **System** tab to verify live OSPi 74HC595 GPIO pins, shift-register bitmasks, Pi CPU temp, memory footprint, live activity log, and signed GitHub auto-updater status.

---

## Day-2 Operations

```bash
# Live service status & logs
sudo systemctl status sprinklrs
sudo journalctl -u sprinklrs -f

# Reset forgotten administrator password (returns web UI to first-run setup)
sudo systemctl stop sprinklrs \
  && sudo -u sprinkler /opt/sprinklrs/sprinklrs --data-dir /var/lib/sprinklrs --reset-admin \
  && sudo systemctl start sprinklrs

# Restart service manually if needed
sudo systemctl restart sprinklrs

# Re-run the interactive manager to update, inspect logs, or uninstall cleanly
curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs/main/deploy/install.sh | sudo bash
```
