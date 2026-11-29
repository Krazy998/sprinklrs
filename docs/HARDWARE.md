# Hardware & Fail-Safe Design (OSPi)

## OSPi 74HC595 Shift-Register Pinout (BCM)

| Signal | 74HC595 Pin | Raspberry Pi BCM GPIO | Physical Header Pin | Notes |
| --- | --- | --- | --- | --- |
| `LATCH` | RCLK (12) | **GPIO 22** | Pin 15 | Rising edge latches shifted bits to outputs |
| `DATA` | SER (14) | **GPIO 27** | Pin 13 | Serial data input, shifted MSB-first |
| `CLOCK` | SRCLK (11) | **GPIO 4** | Pin 7 | Rising edge shifts 1 bit |
| `OE` | OE (13) | **GPIO 17** | Pin 11 | **Active LOW** (`HIGH` = all outputs disabled) |

### Chained Expansion Boards
Each OSPi board (main board + daisy-chained 8-station expansion boards) adds one 8-bit 74HC595 register (`--boards N`, giving `8 * N` zones). Bits are shifted MSB-first across the full chain so Zone 1 lands on `Q0` of the main board.

## Fail-Safe Layers

1. **Boot initialization**: `OE` is configured HIGH *first* before shifting out all zeros, preventing boot-time valve chatter.
2. **Rising-edge solenoid stagger**: When transitioning states, closing valves turn off immediately, while newly opening valves energize one-by-one (default `150ms` apart) to keep 24VAC transformer inrush current low.
3. **Hard per-zone runtime fuse**: `RuntimeFuseGuard` enforces an independent hard cap per zone regardless of schedule bugs or stuck commands.
4. **Process shutdown & panic safety**:
   - `SIGTERM` / `SIGINT` triggers explicit `emergency_all_off()`.
   - `OspiDriver::drop` pulls `OE=HIGH` and shifts all zeros (`panic = "unwind"` is deliberately preserved in release builds).
5. **OS-level watchdog & least privilege**:
   - Runs as unprivileged user `sprinkler` in the `gpio` group with `DeviceAllow=/dev/gpiomem rw`.
   - `systemd` `WatchdogSec=30` restarts the service if the main loop stalls.

## Sensor Inputs (Planned)
- **Rain / Soil Sensor**: Debounced digital GPIO input (configurable active-low / active-high and debounce duration).
- **Flow Meter**: Interrupt-driven pulse counter with configurable pulses/liter calibration, idle leak detection, and active burst cutoff.
