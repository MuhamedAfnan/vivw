# PySide6 Explained — Through the VIVW GUI

**Qt** is a C++ GUI framework; **PySide6** is the official Python binding (Qt for Python).

## Script vs GUI application

| Ordinary script | Qt application |
|---|---|
| Runs top to bottom, then exits | `app.exec()` starts the **event loop** and waits |
| You call functions in order | Qt calls *your* functions when events happen |
| Blocking is fine | Blocking freezes the whole window |

## Widgets and layouts
`QPushButton`, `QLabel`, `QComboBox`, `QDoubleSpinBox`, `QPlainTextEdit`, `QTableWidget`,
`QGroupBox`, `QTabWidget`; `pyqtgraph.PlotWidget` for fast plots. Layouts (`QVBoxLayout`,
`QHBoxLayout`, `QFormLayout`, `QGridLayout`) position widgets and resize them automatically.

## Signals and slots
- A **signal** is an event a Qt object emits (`clicked`, `toggled`, `timeout`).
- A **slot** is any callable that reacts.
- `button.clicked.connect(self.on_connect_clicked)` wires them.
- Custom signals: `request_requested = Signal(str, object)` on the main window;
  `reply_received = Signal(str, object)` on the worker.

Analogy: a signal is like an interrupt line, a slot like its handler, `connect` like
registering the ISR.

## The responsiveness problem (demonstrated)
Phase 2 added `slow_status` (3 s). Calling it directly from a slot stopped the heartbeat
clock, blocked window dragging, and the "Waiting…" text never appeared — the event loop
was blocked.

## The fix: QThread worker
```python
self.worker_thread = QThread(self)
self.worker = DaemonWorker()
self.worker.moveToThread(self.worker_thread)          # worker lives in the thread
self.request_requested.connect(self.worker.handle_request)  # GUI -> worker (queued)
self.worker.reply_received.connect(self.on_reply)           # worker -> GUI (queued)
self.worker_thread.start()
```
Because sender and receiver live in different threads, Qt delivers these signals through
**queued connections**: arguments are copied into the receiver's event queue. Widgets are
only ever touched from the GUI thread.

## Timers
`QTimer` with `timeout` drives polling: 50 ms for IMU samples, 100 ms for I/O, 500 ms for
the bus log. A `waiting_for_sample` flag prevents piling up requests if the daemon is slow.

## Structure
| File | Role |
|---|---|
| `daemon_client.py` | Pure Python TCP client — testable without Qt |
| `worker.py` | Owns the client, runs in the QThread |
| `main.py` | Main window, IMU tab, routes replies to the right panel |
| `io_panel.py` | Analog / Digital I/O tab |
| `validation_panel.py` | Validation tab, CSV/JSON export |

Replies are routed by command name (`IO_COMMANDS`, `run_tests`) so each panel only handles
its own data.

## Clean shutdown
`closeEvent` stops timers, then `worker_thread.quit()` and `wait()` so the thread ends
before the window is destroyed.
