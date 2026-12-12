# Architecture

## 1. Intended real system vs this simulation

```
REAL SYSTEM (hypothetical — the ST job description does not specify details)

 PC: PySide6 GUI ──► Rust daemon ──host link──► STM32 firmware ──SPI/I²C/I3C──► IMU
                                  (USB? UART?      │                  ▲
                                   not specified)  └─ ADC/DAC/GPIO ───┘ via custom daughterboard

THIS PROJECT (software only)

 PC: PySide6 GUI ──TCP/JSON Lines──► Rust daemon ──Transport trait──► SimTransport
                                                                     ├─ SimBus (SPI/I²C byte level)
                                                                     └─ VirtualImu
                                          └── SignalBoard (virtual ADC/DAC/GPIO)
```

Two different links must never be confused:

| Link | Real system | This project |
|---|---|---|
| **Host link** (PC ↔ STM32) | Unknown: USB CDC, UART, Ethernet… | Local TCP, JSON Lines (GUI ↔ daemon) |
| **Device link** (STM32 ↔ IMU) | SPI, I²C, I3C on the daughterboard | `bus.rs` byte-level simulation |

## 2. Components and responsibilities

| Component | File(s) | Responsibility |
|---|---|---|
| GUI | `main.py`, `io_panel.py`, `validation_panel.py` | Display, user input, plots, reports. No hardware logic. |
| GUI worker | `worker.py` | Runs blocking network calls in a `QThread`. |
| GUI client | `daemon_client.py` | TCP connection, JSON Lines framing, error mapping. No Qt. |
| Protocol types | `protocol.rs` | `Request` / `Response` structs, serialized with serde. |
| Server | `server.rs` | TCP listener, one thread per client, command dispatch, shared state. |
| Hardware abstraction | `transport.rs` | `Transport` trait; `SimTransport` implementation. |
| Bus simulation | `bus.rs` | SPI/I²C transaction encoding, faults, communication log. |
| IMU model | `imu.rs` | Register file, ODR/full-scale decoding, measurement generation. |
| Board model | `signals.rs` | ADC, DAC (DC/sine), GPIO (levels/pulses), loopbacks. |
| Test engine | `validation.rs` | 14 ordered, deterministic validation tests. |

## 3. Data flow: one button click

Example: **Read WHO_AM_I** on SPI.

1. `QPushButton.clicked` (signal) → lambda slot → `MainWindow.send("read_reg", addr=0)`.
2. `send` emits `request_requested(cmd, args)`; Qt queues it to the **worker thread**.
3. `DaemonWorker.handle_request` → `DaemonClient.request` writes
   `{"id":17,"cmd":"read_reg","args":{"addr":0}}\n` to the TCP socket.
4. Daemon thread for this client reads one line (`BufRead::lines`), locks the shared
   `Mutex<DaemonState>`, calls `handle_line`.
5. `read_reg` → `device(state)?` (must be connected) → `Transport::read_reg(0x00)`.
6. `SimTransport` gets the true value from `VirtualImu`, passes it through `SimBus::read`,
   which applies any fault and logs `SPI RD CS low | MOSI: 80 00 | MISO: -- A1 | CS high`.
7. Result → `Response::success` → serialized → `\n` → back to Python.
8. Worker emits `reply_received(cmd, data)` → **GUI thread** slot `on_reply` →
   `show_id(0xA1)` → label turns green (or red on mismatch).

## 4. Threading model

| Where | Threads | Why |
|---|---|---|
| GUI | Qt main thread (event loop) + one `QThread` worker | Blocking I/O must never run in the event loop (demonstrated in Phase 2 with `slow_status`). |
| Daemon | Main thread accepts connections; one thread per client | Several clients (GUI, scripts) at the same time. |
| Shared daemon state | `Arc<Mutex<DaemonState>>` | One device, one board, shared by all clients; the lock is held for one request only. |

Known limitation: a long command (e.g. `slow_status`) holds the lock and delays other
clients. A real daemon would separate slow operations or use a dedicated hardware thread.

## 5. Key design decisions

| Decision | Reason | Alternative considered |
|---|---|---|
| GUI and daemon in separate processes | GUI freezes cannot stop acquisition; scripts can drive the daemon | One Python program |
| TCP + JSON Lines | Simple, debuggable, language-independent; newline framing | gRPC, ZeroMQ (more dependencies) |
| `id` in every request | Match replies to requests | — |
| Units in field names (`accel_g`, `voltage_v`) | Avoid unit mistakes between components | Implicit units |
| `Transport` trait | Simulator replaceable by real hardware without touching commands | Calling the simulator directly |
| Standard-library threads, no async runtime | Small number of clients; easier to understand | tokio |
| Deterministic noise (seeded xorshift) | Repeatable tests | Random crate |
| Fresh simulated device per validation run | Repeatable results, independent of GUI state | Testing the live connected device |

## 6. Limitations (honest list)

- No FIFO, no I3C, no temperature model, no real timing.
- `read_sample` generates one sample per request; the ODR is stored, not enforced.
- The board (`signals.rs`) is not routed through `Transport` (kept separate for clarity).
- GUI polling rates (20 Hz IMU, 10 Hz I/O) limit what can be seen; a real logic
  analyser samples at MHz rates.
