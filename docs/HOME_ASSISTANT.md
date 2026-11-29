# Home Assistant Integration (MQTT Auto-Discovery)

`sprinklrs` integrates natively with Home Assistant over MQTT without requiring any custom HACS integration.

## Availability (LWT)
- Availability topic: `sprinklrs/availability`
- Birth payload: `online` (retained)
- Last Will & Testament (LWT) payload: `offline` (retained)

## Planned Entity Mapping

| HA Platform | Entity | Purpose |
| --- | --- | --- |
| `valve` | Zone 1..N | Open/close individual irrigation zones with live state |
| `switch` | System Pause, Rain Delay | Pause queue or toggle rain delay |
| `button` | Emergency All-Off, Skip Zone, Check Updates | Instant operational actions |
| `number` | Rain Delay Hours, Quick-Run Minutes | Adjustable control parameters |
| `sensor` | Weather ETo Scale (%), Flow Rate (L/min), Active Remaining (s) | Live telemetry & weather scaling |
| `binary_sensor` | Rain Sensor, Soil Wet, Leak/Burst Alarm | Hardware sensor & safety states |
| `update` | Firmware Update | Reports latest GitHub release & triggers safe idle-deferred install |

Discovery payloads are published retained under `homeassistant/<component>/sprinklrs/<object_id>/config` referencing a shared `sprinklrs` device block.
