# GUI ↔ Daemon Protocol (v1.0)

Transport: TCP, `127.0.0.1:7878` (local only). Framing: **JSON Lines** — one UTF-8 JSON
object per line, terminated by `\n`. Several clients may connect at once; they share one
daemon state.

## Messages

Request: `{"id": 12, "cmd": "read_reg", "args": {"addr": 0}}`
(`args` may be omitted.)

Success: `{"id": 12, "ok": true, "data": {"addr": 0, "value": 161}}`

Failure: `{"id": 12, "ok": false, "error": {"code": "NOT_CONNECTED", "message": "no device connected"}}`

JSON has no hex literals: `0x40` is sent as `64`.

## Units rule

Units are part of field names: `_g`, `_dps`, `_v`, `_hz`, `_s`.

## Commands

### Daemon
| cmd | args | data |
|---|---|---|
| `ping` | — | `reply` |
| `get_status` | — | `version`, `uptime_s`, `requests_handled`, `device_connected`, `backend` |
| `slow_status` | `delay_ms` | `slept_ms` (demo of a slow operation) |

### IMU (through the Transport)
| cmd | args | data |
|---|---|---|
| `connect` | `profile` (`SIM-IMU-A`/`SIM-IMU-B`), `bus` (`spi`/`i2c`) | `who_am_i`, `id_ok`, `backend` |
| `disconnect` | — | `connected: false` |
| `read_reg` | `addr` 0..255 | `addr`, `value` |
| `write_reg` | `addr`, `value` | `addr`, `value` |
| `read_sample` | — | `accel_g[3]`, `gyro_dps[3]` |
| `inject_fault` | `fault` (`none`/`disconnected`/`bit_flip`) | `fault` |
| `get_bus_log` | — | `entries[]` of `{seq, text, ok}` (drained) |

### Virtual daughterboard I/O
| cmd | args | data |
|---|---|---|
| `signal_info` | — | `vref_v`, `adc_bits`, `dac_bits`, channel counts, `loopbacks` |
| `adc_read_all` | — | `t_s`, `ain_codes[4]`, `ain_v[4]`, `aout_v[2]` |
| `set_ain_source` | `channel` 0..2, `voltage_v` | echo |
| `dac_set` | `channel` 0..1, `voltage_v` | `code`, `voltage_v` (actual, quantized) |
| `dac_sine` | `channel`, `offset_v`, `amplitude_v`, `freq_hz` | echo |
| `gpio_read` | — | `t_s`, `levels[8]`, `directions[8]` |
| `gpio_write` | `channel` 4..7, `level` | echo |
| `gpio_pulse` | `channel` 4..7, `freq_hz`, `duty` (0..1) | echo |
| `gpio_set_input` | `channel` 0..2, `level` | echo |

### Validation
| cmd | args | data |
|---|---|---|
| `run_tests` | `profile`, `bus`, `fault` | `config`, `summary{total,pass,fail,skip}`, `results[]` |

## Error codes

`BAD_REQUEST`, `UNKNOWN_CMD`, `NOT_CONNECTED`, `BUS_ERROR`, `READ_ONLY`, `OUT_OF_RANGE`.

## Simulated register map (invented — not a real ST device)

| Addr | Name | Access | Meaning |
|---|---|---|---|
| 0x00 | WHO_AM_I | R | 0xA1 (SIM-IMU-A), 0xB2 (SIM-IMU-B) |
| 0x01 | CTRL_ACC | R/W | bits 7:4 ODR code (0 = off, 1..6 = 12.5…416 Hz), bits 1:0 full scale (±2/4/8/16 g) |
| 0x02 | CTRL_GYR | R/W | same layout (±250/500/1000/2000 °/s) |
| 0x03 | STATUS | R | bit0 accel data ready, bit1 gyro data ready |
| 0x10–0x15 | OUT_ACC X/Y/Z | R | int16, little-endian |
| 0x16–0x1B | OUT_GYR X/Y/Z | R | int16, little-endian |

Simulated I²C 7-bit address: 0x2A (write byte 0x54, read byte 0x55).
SPI convention used: MSB of the first byte = 1 for read.
