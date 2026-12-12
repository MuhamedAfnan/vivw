"""VIVW GUI — Phase 2 step 5: responsive GUI with a background worker."""
import sys
import time

from PySide6.QtCore import QThread, QTimer, Signal, Slot
from PySide6.QtWidgets import (QApplication, QLabel, QMainWindow,
                               QPushButton, QVBoxLayout, QWidget)

from vivw_gui.worker import DaemonWorker


class MainWindow(QMainWindow):
    # Signal emitted FROM the GUI thread TO the worker thread
    request_requested = Signal(str, object)   # (cmd, args dict)

    def __init__(self):
        super().__init__()
        self.setWindowTitle("VIVW — Virtual IMU Validation Workbench (simulation)")
        self.resize(520, 220)

        # Widgets
        self.status_button = QPushButton("Get daemon status")
        self.slow_button = QPushButton("Slow request (3 s, simulated slow hardware)")
        self.status_label = QLabel("Not connected")
        self.heartbeat_label = QLabel()

        layout = QVBoxLayout()
        for w in (self.status_button, self.slow_button,
                  self.status_label, self.heartbeat_label):
            layout.addWidget(w)
        central = QWidget()
        central.setLayout(layout)
        self.setCentralWidget(central)

        # Background thread + worker
        self.worker_thread = QThread(self)
        self.worker = DaemonWorker()
        self.worker.moveToThread(self.worker_thread)   # worker now lives in that thread

        # Cross-thread wiring (signals only!)
        self.request_requested.connect(self.worker.handle_request)
        self.worker.reply_received.connect(self.on_reply)
        self.worker.request_failed.connect(self.on_failure)
        self.worker_thread.start()

        # Buttons
        self.status_button.clicked.connect(lambda: self.send("get_status"))
        self.slow_button.clicked.connect(lambda: self.send("slow_status", delay_ms=3000))

        # Heartbeat: proves the event loop is alive
        self.timer = QTimer(self)
        self.timer.timeout.connect(self.update_heartbeat)
        self.timer.start(100)

    def send(self, cmd, **args):
        """Called in the GUI thread: returns immediately."""
        self.status_label.setText(f"Waiting for '{cmd}'...")
        self.request_requested.emit(cmd, args)

    @Slot(str, object)
    def on_reply(self, cmd, data):
        """Runs in the GUI thread when the worker has an answer."""
        if cmd == "get_status":
            self.status_label.setText(
                f"Daemon {data['version']} OK  |  uptime {data['uptime_s']:.1f} s  |  "
                f"requests {data['requests_handled']}")
        elif cmd == "slow_status":
            self.status_label.setText(f"Slow request finished after {data['slept_ms']} ms")

    @Slot(str, str)
    def on_failure(self, cmd, message):
        self.status_label.setText(f"Error in '{cmd}': {message}")

    def update_heartbeat(self):
        tenths = int(time.time() * 10) % 10
        self.heartbeat_label.setText(f"GUI heartbeat: {time.strftime('%H:%M:%S')}.{tenths}")

    def closeEvent(self, event):
        """Stop the worker thread cleanly when the window closes."""
        self.worker_thread.quit()
        self.worker_thread.wait()
        super().closeEvent(event)


def main():
    app = QApplication(sys.argv)
    window = MainWindow()
    window.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()