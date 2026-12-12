# Testing Strategy

Two kinds of tests, with different goals:

| | Unit tests (`cargo test`) | Validation tests (Validation tab) |
|---|---|---|
| Question | Is **our software** correct? | Is **the device** behaving correctly? |
| Target | Rust modules | The (simulated) device under test |
| Count | 36 | 14 |
| Run by | Developer, CI | Operator / validation engineer |

## Principles

1. **Deterministic and repeatable.** Every validation run uses a fresh simulated device and
   board with seeded noise → same inputs, same results.
2. **Expected vs actual, every time.** Each test records name, objective, expected, actual,
   PASS/FAIL/SKIP and error details.
3. **Never trust "no bus error" alone.** The bit-flip fault passes the connection test but
   fails identification, register read-back, ODR, plausibility and interrupt tests.
4. **Fault injection proves the tests can fail.** A test that never fails proves nothing.
5. **Honest SKIP.** FIFO is not modelled; the test reports SKIP with a reason instead of a
   fake PASS.
6. **Self-checking bench.** Loopbacks (AOUT0 → AIN3, GPIO4 → GPIO3) validate the bench's
   own forcing and monitoring paths.
7. **Tolerances, not equality,** for analog values (±10 mV, ±0.05 g).

## The 14 validation tests

| # | Test | Pass criterion |
|---|---|---|
| 1 | Device connection | WHO_AM_I transaction completes without bus error |
| 2 | Device identification | WHO_AM_I equals the profile's ID |
| 3 | Register write/read | CTRL_ACC reads back 0x41 |
| 4 | Accelerometer data availability | Two consecutive samples differ |
| 5 | Gyroscope data availability | Two consecutive samples differ |
| 6 | ODR configuration | 5/5 ODR codes read back |
| 7 | Measurement plausibility | Mean of 50 samples: \|ax\|,\|ay\| < 0.05 g, \|az−1\| < 0.05 g, \|gyro\| < 5 °/s |
| 8 | FIFO operation | SKIP — not modelled |
| 9 | Interrupt event | STATUS = 0x03 after a new sample |
| 10 | GPIO forcing | GPIO4 HIGH/LOW seen on GPIO3 |
| 11 | Analog input measurement | 1.000 V ± 10 mV on AIN0 |
| 12 | Analog output configuration | AIN3 = forced AOUT0 ± 10 mV |
| 13 | Communication failure detection | Missing sensor detected (bus error or ID mismatch) |
| 14 | Disconnection recovery | WHO_AM_I correct after reconnection |

## Observed results

| Configuration | Result | Notes |
|---|---|---|
| SIM-IMU-A, SPI, no fault | 13 pass, 0 fail, 1 skip | Healthy device |
| SIM-IMU-A, SPI, bit flip | 8 pass, 5 fail, 1 skip | #2 0xA5, #3 0x45, #6, #7 gyro ≈ 8 °/s, #9 0x07 |
| SIM-IMU-A, SPI, disconnected | #1 PASS, #2 FAIL | SPI cannot see the missing sensor; ID check does |
| SIM-IMU-A, I²C, disconnected | #1 FAIL with NACK | I²C detects it at bus level |

## Reports
CSV (for spreadsheets) and JSON (for tools) in `reports/`, with timestamp, configuration,
summary and every test line. Marked as simulation.

## What would change on real hardware
Tolerances from datasheets, temperature and supply conditions, statistics over many samples
and many parts, timing checks with instruments, traceable reports per device serial number.
