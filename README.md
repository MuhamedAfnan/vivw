# VIVW — Virtual IMU Validation Workbench

A **software-in-the-loop** demonstration of a MEMS IMU validation platform, built as a
learning project to prepare for an internship on ST's next-generation IMU validation
platform (STM32 firmware, Rust PC daemon, PySide6 GUI, custom daughterboards).

> **Everything here is simulated.** There is no STM32, no daughterboard and no physical
> IMU. Register maps, device IDs, voltage ranges and channel maps are **invented or
> illustrative** and do not describe any real STMicroelectronics product or ST's actual
> platform. The simulation validates *software architecture and test logic*, not
> electrical performance.

## What it does

| Feature | Where |
|---|---|
| Connect to a simulated 6-axis IMU (SIM-IMU-A / SIM-IMU-B) over simulated **SPI or I²C** | IMU tab |
| Read `WHO_AM_I`, write control registers (ODR, full scale), live accel/gyro plots | IMU tab |
| Register-transaction **communication log** (CS/MOSI/MISO, START/ACK/NACK/STOP) | IMU tab |
| **Fault injection**: sensor disconnected, bit flip on data | IMU tab |
| Analog **monitoring** (12-bit ADC) and **forcing** (12-bit DAC, DC or sine) | Analog / Digital I/O tab |
| Digital **monitoring** and **forcing** (GPIO HIGH/LOW, pulses with frequency and duty cycle) | Analog / Digital I/O tab |
| Loopbacks (AOUT0 → AIN3, GPIO4 → GPIO3) so the bench can check itself | Analog / Digital I/O tab |
| **14 automated validation tests**, PASS/FAIL/SKIP, CSV and JSON reports | Validation tab |

## Architecture in one picture

```
 PySide6 GUI (Python)                 Rust daemon (vivw-daemon)
 ┌──────────────────────┐  TCP       ┌──────────────────────────────────────────┐
 │ IMU tab              │  127.0.0.1 │ server.rs   thread per client,           │
 │ Analog/Digital I/O   │◄──────────►│             Arc<Mutex<DaemonState>>      │
 │ Validation tab       │ JSON Lines │ validation.rs  14-test engine            │
 │ worker.py (QThread)  │   :7878    │ transport.rs   Transport trait (HAL)     │
 └──────────────────────┘            │   └─ SimTransport ─ bus.rs (SPI/I²C sim) │
                                     │                  └ imu.rs (virtual IMU)  │
                                     │ signals.rs  virtual daughterboard I/O    │
                                     └──────────────────────────────────────────┘
```

Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Requirements (Windows)

| Tool | Version used | Install |
|---|---|---|
| Python | 3.13 (64-bit) | python.org |
| Rust + Cargo | stable (1.100 at time of writing) | rustup.rs, with the MSVC toolchain |
| Visual Studio Build Tools | "Desktop development with C++" | offered by rustup-init |
| PySide6, pyqtgraph | 6.12, 0.14 | `pip` inside `.venv` (below) |
| Git | any recent | git-scm.com |

## Installation (PowerShell)

```powershell
cd $HOME\vivw

# Python virtual environment + GUI libraries
python -m venv .venv
Set-ExecutionPolicy -Scope CurrentUser RemoteSigned   # answer Y once
.\.venv\Scripts\Activate.ps1
python -m pip install PySide6 pyqtgraph

# Build and test the Rust daemon
cd daemon
cargo test          # expected: 36 passed; 0 failed
cd ..
```

If your antivirus blocks freshly built `.exe` files ("Access is denied (os error 5)"),
add an exclusion for the `vivw` folder.

## Running

```powershell
cd $HOME\vivw
.\start_vivw.ps1
```

This opens the daemon in its own PowerShell window and then the GUI.
**To stop:** close the GUI, then press **Ctrl+C** in the daemon window.

Manual alternative (two windows):

```powershell
# Window A — daemon
cd $HOME\vivw\daemon
cargo run

# Window B — GUI
cd $HOME\vivw
.\.venv\Scripts\Activate.ps1
cd gui
python -m vivw_gui.main
```

Command-line check without the GUI: `python scripts\smoke_client.py`.

## Project layout

```
vivw/
├── README.md
├── start_vivw.ps1                 one-command start
├── daemon/                        Rust daemon (Cargo project)
│   └── src/
│       ├── main.rs                entry point
│       ├── protocol.rs            Request / Response types (serde)
│       ├── server.rs              TCP, JSON Lines, threads, command dispatch
│       ├── transport.rs           Transport trait (hardware abstraction) + SimTransport
│       ├── bus.rs                 simulated SPI / I²C transactions, faults, log
│       ├── imu.rs                 virtual IMU: registers, ODR, full scale, noise, bias
│       ├── signals.rs             virtual daughterboard: ADC, DAC, GPIO, pulses
│       └── validation.rs          automated test engine (14 tests)
├── gui/vivw_gui/
│   ├── main.py                    main window, IMU tab, tab routing
│   ├── worker.py                  QThread worker (keeps GUI responsive)
│   ├── daemon_client.py           TCP + JSON Lines client (no Qt)
│   ├── io_panel.py                Analog / Digital I/O tab
│   └── validation_panel.py        Validation tab + CSV/JSON export
├── scripts/smoke_client.py        minimal protocol test
├── reports/                       exported test reports (git-ignored)
└── docs/                          documentation (see below)
```

## Documentation

| File | Content |
|---|---|
| [ARCHITECTURE.md](docs/ARCHITECTURE.md) | Components, data flow, threading, design decisions |
| [PROTOCOL.md](docs/PROTOCOL.md) | GUI ↔ daemon JSON Lines contract, all commands |
| [COMMUNICATION_PROTOCOLS.md](docs/COMMUNICATION_PROTOCOLS.md) | SPI, I²C, I3C, UART, USB |
| [MEMS_IMU_FUNDAMENTALS.md](docs/MEMS_IMU_FUNDAMENTALS.md) | Accelerometers, gyroscopes, key parameters |
| [STM32_FUNDAMENTALS.md](docs/STM32_FUNDAMENTALS.md) | What real firmware would need |
| [ANALOG_DIGITAL_IO.md](docs/ANALOG_DIGITAL_IO.md) | Monitoring vs forcing, ADC, DAC, GPIO |
| [RUST_EXPLAINED.md](docs/RUST_EXPLAINED.md) | The Rust concepts used in the daemon |
| [PYSIDE6_EXPLAINED.md](docs/PYSIDE6_EXPLAINED.md) | Qt event loop, signals/slots, worker thread |
| [TESTING_STRATEGY.md](docs/TESTING_STRATEGY.md) | Unit tests + validation tests philosophy |
| [HARDWARE_TRANSLATION.md](docs/HARDWARE_TRANSLATION.md) | Replacing the simulation with real hardware |
| [INTERVIEW_PREP.md](docs/INTERVIEW_PREP.md) | Pitch, demo script, Q&A, French versions |

## Implemented vs hypothetical

| Implemented (in simulation) | Not implemented / hypothetical |
|---|---|
| Register-level SPI/I²C transactions and log | Electrical waveforms, timing, CPOL/CPHA edges |
| Virtual IMU with bias, noise, saturation, data-ready flags | FIFO, I3C, temperature drift, real noise density |
| ADC/DAC/GPIO model with quantization and loopbacks | Real voltage accuracy, settling, drive strength |
| Transport trait ready for a real backend | STM32 firmware, host link (USB/UART), daughterboard PCB |
| 14 deterministic validation tests + reports | Tests against physical sensors |
