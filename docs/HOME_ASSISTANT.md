# Home Assistant Integration (MQTT Auto-Discovery + Custom Card)

`sprinklrs` integrates natively with Home Assistant over MQTT without requiring any custom HACS backend integration.

## Availability (LWT)
- Availability topic: `sprinklrs/availability`
- Birth payload: `online` (retained)
- Last Will & Testament (LWT) payload: `offline` (retained)

## Auto-Discovered Entities

| HA Platform | Entity | Purpose |
| --- | --- | --- |
| `valve` | Zone 1..N | Open/close individual enabled irrigation zones with live state |
| `switch` | System Pause, Rain Delay | Toggle persistent Standby/Pause or 24h rain delay |
| `button` | Emergency All-Off, Skip Active Zone, Zone Walk-Test, Clear Safety Alarms, Check Firmware Updates | Instant operational actions |
| `number` | Rain Delay Hours (`0–168h`), Default Quick-Run Minutes (`1–120m`), Global Water Scale (`10–200%`) | Adjustable control parameters |
| `sensor` | Weather ETo Scale (`%`), Water Flow Rate (`L/min`), **Total Water Metered (`L`, `device_class: water`, `state_class: total_increasing`)**, Previous 48h Rainfall (`mm`), Active Zone Remaining (`s`), Next Scheduled Run, Last Safety Trip | Live telemetry, scheduling status, and **HA Energy / Water Dashboard** integration |
| `binary_sensor` | Rain Sensor, Soil Moisture Wet, Leak / Burst Alarm, Blackout Window Active | Hardware sensor & restriction/safety states (disabled GPIO sensors automatically publish `unavailable` instead of false `Dry` / `0 L/min`) |
| `update` | Firmware | Reports latest GitHub release & triggers safe idle-deferred install |

Discovery payloads are published retained under `homeassistant/<component>/sprinklrs/<object_id>/config` referencing a shared `sprinklrs` device block. MQTT authentication (username/password) and encrypted MQTTS (system root CAs, custom CA PEM, or LAN self-signed skip-verify) are configured in **Settings → Home Assistant MQTT Auto-Discovery**.

### Home Assistant Energy / Water Dashboard
Because **Total Water Metered** publishes `device_class: water` and `state_class: total_increasing` in Liters (`L`), you can add it directly under **Settings → Dashboards → Energy → Water consumption → Add water source**!

---

## Zero-Config Lovelace Dashboard Card (`Krazy998/sprinklrs-card`)

The companion Lovelace card lives in its own HACS-compatible repository at **[Krazy998/sprinklrs-card](https://github.com/Krazy998/sprinklrs-card)**. It is a single-file, zero-dependency custom card that **automatically maps every valve, sensor, switch, number, button, and firmware entity** simply by pointing it at your `sprinklrs Irrigation Controller` device (or leaving `device_id` blank to auto-detect it).

### Option A — Install via HACS (Recommended)

[![Open your Home Assistant instance and open a repository inside the Home Assistant Community Store.](https://my.home-assistant.io/badges/hacs_repository.svg)](https://my.home-assistant.io/redirect/hacs_repository/?owner=Krazy998&repository=sprinklrs-card&category=plugin)

1. Click **Open in HACS** above (or add `https://github.com/Krazy998/sprinklrs-card` under **HACS → ⋮ → Custom repositories** with category **Dashboard**).
2. Download **sprinklrs Irrigation Controller Card** and refresh your browser (`Ctrl+Shift+R`).

### Option B — Manual Install
1. Download `sprinklrs-card.js` into `/config/www/`:
   ```bash
   mkdir -p /config/www
   curl -fsSL https://raw.githubusercontent.com/Krazy998/sprinklrs-card/main/sprinklrs-card.js \
     -o /config/www/sprinklrs-card.js
   ```
2. In Home Assistant, go to **Settings → Dashboards → ⋮ (top right) → Resources → Add Resource**:
   - **URL**: `/local/sprinklrs-card.js`
   - **Resource type**: **JavaScript Module**
3. Refresh your browser (`Ctrl+Shift+R`).

### Add the Card (Visual Picker — No YAML Required)
1. Edit any Dashboard → **Add Card** → search for **sprinklrs Irrigation Controller**.
2. Optionally pick your **sprinklrs Device** from the MQTT device dropdown (or leave it empty to auto-detect), set your preferred Title and Columns (`1–4`), and click **Save**.

Or via minimal YAML:
```yaml
type: custom:sprinklrs-card
title: Sprinklers
columns: 2
```
