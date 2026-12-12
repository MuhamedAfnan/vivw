"""VIVW GUI — Phase 3: connect to the simulated IMU and plot live data."""
import sys
from collections import deque

import pyqtgraph as pg
from PySide6.QtCore import QThread, QTimer, Signal, Slot
from PySide6.QtWidgets import (QApplication, QComboBox, QFormLayout, QGroupBox,
                               QHBoxLayout, QLabel, QMainWindow, QPushButton,
                               QVBoxLayout, QWidget)

from vivw_gui.worker import DaemonWorker

# Simulated register map — must match daemon/src/imu.rs (invented, not a real ST device)
REG_CTRL_ACC = 0x01
REG_CTRL_GYR = 0x02

ODR_CHOICES = [("12.5 Hz", 1), ("26 Hz", 2), ("52 Hz", 3), ("104 Hz", 4), ("208 Hz", 5)]
ACC_FS_CHOICES = [("±2 g", 0), ("±4 g", 1), ("±8 g", 2), ("±16 g", 3)]
GYR_FS_CHOICES = [("±250 °/s", 0), ("±500 °/s", 1), ("±1000 °/s", 2), ("±2000 °/s", 3)]

HISTORY = 200        # number of points kept on each plot
POLL_MS = 50         # GUI requests one sample every 50 ms (20 Hz display rate)
AXIS_COLORS = ("r", "g", "b")


class MainWindow(QMainWindow):
    # GUI thread -> worker thread
    request_requested = Signal(str, object)

    def __init__(self):
        super().__init__()
        self.setWindowTitle("VIVW — Virtual IMU Validation Workbench (simulation)")
        self.resize(1000, 650)
        self.connected = False
        self.waiting_for_sample = False

        # ---------- Left panel: device control ----------
        self.profile_box = QComboBox()
        self.profile_box.addItems(["SIM-IMU-A", "SIM-IMU-B"])
        self.odr_box = self._combo(ODR_CHOICES, default=3)
        self.acc_fs_box = self._combo(ACC_FS_CHOICES, default=0)
        self.gyr_fs_box = self._combo(GYR_FS_CHOICES, default=0)

        self.connect_button = QPushButton("Connect")
        self.apply_button = QPushButton("Apply configuration")
        self.stream_button = QPushButton("Start live data")
        self.stream_button.setCheckable(True)

        form = QFormLayout()
        form.addRow("Profile", self.profile_box)
        form.addRow("ODR (register)", self.odr_box)
        form.addRow("Accel full scale", self.acc_fs_box)
        form.addRow("Gyro full scale", self.gyr_fs_box)
        form.addRow(self.connect_button)
        form.addRow(self.apply_button)
        form.addRow(self.stream_button)
        device_group = QGroupBox("Simulated device")
        device_group.setLayout(form)

        self.status_label = QLabel("Not connected")
        self.status_label.setWordWrap(True)
        self.config_label = QLabel("")
        self.config_label.setWordWrap(True)
        self.values_label = QLabel("")
        self.values_label.setStyleSheet("font-family: Consolas, monospace;")

        left = QVBoxLayout()
        left.addWidget(device_group)
        left.addWidget(self.status_label)
        left.addWidget(self.config_label)
        left.addWidget(self.values_label)
        left.addStretch()

        # ---------- Right panel: live plots ----------
        self.acc_plot = pg.PlotWidget(title="Accelerometer (g) — simulated")
        self.gyr_plot = pg.PlotWidget(title="Gyroscope (°/s) — simulated")
        self.acc_curves = self._make_curves(self.acc_plot)
        self.gyr_curves = self._make_curves(self.gyr_plot)
        self.acc_data = [deque(maxlen=HISTORY) for _ in range(3)]
        self.gyr_data = [deque(maxlen=HISTORY) for _ in range(3)]

        right = QVBoxLayout()
        right.addWidget(self.acc_plot)
        right.addWidget(self.gyr_plot)

        root = QHBoxLayout()
        root.addLayout(left, 1)
        root.addLayout(right, 3)
        central = QWidget()
        central.setLayout(root)
        self.setCentralWidget(central)

        # ---------- Background worker thread ----------
        self.worker_thread = QThread(self)
        self.worker = DaemonWorker()
        self.worker.moveToThread(self.worker_thread)
        self.request_requested.connect(self.worker.handle_request)
        self.worker.reply_received.connect(self.on_reply)
        self.worker.request_failed.connect(self.on_failure)
        self.worker_thread.start()

        # ---------- Signals -> slots ----------
        self.connect_button.clicked.connect(self.on_connect_clicked)
        self.apply_button.clicked.connect(self.apply_config)
        self.stream_button.toggled.connect(self.on_stream_toggled)

        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(self.poll_sample)

        self._set_connected(False)

    # ---------- Small helpers ----------
    def _combo(self, choices, default):
        box = QComboBox()
        for label, code in choices:
            box.addItem(label, code)      # visible text + hidden register code
        box.setCurrentIndex(default)
        return box

    def _make_curves(self, plot):
        plot.addLegend()
        plot.showGrid(x=True, y=True)
        return [plot.plot(pen=pg.mkPen(color, width=1), name=axis)
                for color, axis in zip(AXIS_COLORS, "XYZ")]

    def _set_connected(self, connected):
        self.connected = connected
        self.connect_button.setText("Disconnect" if connected else "Connect")
        self.profile_box.setEnabled(not connected)
        self.apply_button.setEnabled(connected)
        self.stream_button.setEnabled(connected)
        if not connected:
            self.stream_button.setChecked(False)

    def send(self, cmd, **args):
        self.request_requested.emit(cmd, args)

    # ---------- Button actions ----------
    def on_connect_clicked(self):
        if self.connected:
            self.stream_button.setChecked(False)
            self.send("disconnect")
        else:
            self.status_label.setText("Connecting...")
            self.send("connect", profile=self.profile_box.currentText())

    def apply_config(self):
        odr = self.odr_box.currentData()
        acc_value = (odr << 4) | self.acc_fs_box.currentData()
        gyr_value = (odr << 4) | self.gyr_fs_box.currentData()
        self.send("write_reg", addr=REG_CTRL_ACC, value=acc_value)
        self.send("write_reg", addr=REG_CTRL_GYR, value=gyr_value)

    def on_stream_toggled(self, running):
        if running:
            for d in self.acc_data + self.gyr_data:
                d.clear()
            self.stream_button.setText("Stop live data")
            self.poll_timer.start(POLL_MS)
        else:
            self.stream_button.setText("Start live data")
            self.poll_timer.stop()
            self.waiting_for_sample = False

    def poll_sample(self):
        if self.waiting_for_sample:     # don't pile up requests
            return
        self.waiting_for_sample = True
        self.send("read_sample")

    # ---------- Replies from the worker ----------
    @Slot(str, object)
    def on_reply(self, cmd, data):
        if cmd == "connect":
            self._set_connected(True)
            self.status_label.setText(
                f"Connected: {data['profile']}  |  WHO_AM_I = 0x{data['who_am_i']:02X}\n"
                f"Backend: {data['backend']}")
            self.apply_config()
        elif cmd == "disconnect":
            self._set_connected(False)
            self.status_label.setText("Disconnected")
            self.values_label.setText("")
        elif cmd == "write_reg":
            self.config_label.setText(
                f"Last register write: 0x{data['value']:02X} -> reg 0x{data['addr']:02X}")
        elif cmd == "read_sample":
            self.waiting_for_sample = False
            self.update_plots(data)

    @Slot(str, str)
    def on_failure(self, cmd, message):
        self.status_label.setText(f"Error in '{cmd}': {message}")
        if cmd == "read_sample":
            self.waiting_for_sample = False
            self.stream_button.setChecked(False)

    def update_plots(self, data):
        for i in range(3):
            self.acc_data[i].append(data["accel_g"][i])
            self.gyr_data[i].append(data["gyro_dps"][i])
            self.acc_curves[i].setData(list(self.acc_data[i]))
            self.gyr_curves[i].setData(list(self.gyr_data[i]))
        a, g = data["accel_g"], data["gyro_dps"]
        self.values_label.setText(
            f"Accel  X {a[0]:+.3f}  Y {a[1]:+.3f}  Z {a[2]:+.3f}  g\n"
            f"Gyro   X {g[0]:+.2f}  Y {g[1]:+.2f}  Z {g[2]:+.2f}  °/s")

    def closeEvent(self, event):
        self.poll_timer.stop()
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