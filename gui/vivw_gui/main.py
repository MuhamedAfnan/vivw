# VIVW GUI - Phase 5: IMU tab + Analog / Digital I/O tab
import html
import sys
from collections import deque

import pyqtgraph as pg
from PySide6.QtCore import QThread, QTimer, Signal, Slot
from PySide6.QtWidgets import (QApplication, QComboBox, QFormLayout, QGroupBox,
                               QHBoxLayout, QLabel, QMainWindow, QPlainTextEdit,
                               QPushButton, QTabWidget, QVBoxLayout, QWidget)

from vivw_gui.io_panel import IO_COMMANDS, IoPanel
from vivw_gui.validation_panel import ValidationPanel
from vivw_gui.worker import DaemonWorker

# Simulated register map - must match daemon/src/imu.rs (invented, not a real ST device)
REG_WHO_AM_I = 0x00
REG_CTRL_ACC = 0x01
REG_CTRL_GYR = 0x02
EXPECTED_WHO_AM_I = {"SIM-IMU-A": 0xA1, "SIM-IMU-B": 0xB2}

BUS_CHOICES = [("SPI", "spi"), ("I²C", "i2c")]
FAULT_CHOICES = [("None (healthy)", "none"),
                 ("Sensor disconnected", "disconnected"),
                 ("Bit flip on data", "bit_flip")]
ODR_CHOICES = [("12.5 Hz", 1), ("26 Hz", 2), ("52 Hz", 3), ("104 Hz", 4), ("208 Hz", 5)]
ACC_FS_CHOICES = [("±2 g", 0), ("±4 g", 1), ("±8 g", 2), ("±16 g", 3)]
GYR_FS_CHOICES = [("±250 °/s", 0), ("±500 °/s", 1), ("±1000 °/s", 2), ("±2000 °/s", 3)]

HISTORY = 200        # points kept on each plot
POLL_MS = 50         # one sample request every 50 ms (20 Hz display rate)
LOG_POLL_MS = 500    # fetch the bus log twice per second
AXIS_COLORS = ("r", "g", "b")


class MainWindow(QMainWindow):
    # GUI thread -> worker thread
    request_requested = Signal(str, object)

    def __init__(self):
        super().__init__()
        self.setWindowTitle("VIVW - Virtual IMU Validation Workbench (simulation)")
        self.resize(1150, 700)
        self.connected = False
        self.waiting_for_sample = False
        self.profile = None

        # ---------- Device group ----------
        self.profile_box = QComboBox()
        self.profile_box.addItems(["SIM-IMU-A", "SIM-IMU-B"])
        self.bus_box = self._combo(BUS_CHOICES, default=0)
        self.odr_box = self._combo(ODR_CHOICES, default=3)
        self.acc_fs_box = self._combo(ACC_FS_CHOICES, default=0)
        self.gyr_fs_box = self._combo(GYR_FS_CHOICES, default=0)

        self.connect_button = QPushButton("Connect")
        self.whoami_button = QPushButton("Read WHO_AM_I")
        self.apply_button = QPushButton("Apply configuration")
        self.stream_button = QPushButton("Start live data")
        self.stream_button.setCheckable(True)

        form = QFormLayout()
        form.addRow("Profile", self.profile_box)
        form.addRow("Bus", self.bus_box)
        form.addRow("ODR (register)", self.odr_box)
        form.addRow("Accel full scale", self.acc_fs_box)
        form.addRow("Gyro full scale", self.gyr_fs_box)
        form.addRow(self.connect_button)
        form.addRow(self.whoami_button)
        form.addRow(self.apply_button)
        form.addRow(self.stream_button)
        device_group = QGroupBox("Simulated device")
        device_group.setLayout(form)

        # ---------- Fault group ----------
        self.fault_box = self._combo(FAULT_CHOICES, default=0)
        self.inject_button = QPushButton("Inject fault")
        fault_form = QFormLayout()
        fault_form.addRow("Fault", self.fault_box)
        fault_form.addRow(self.inject_button)
        fault_group = QGroupBox("Fault injection (simulation only)")
        fault_group.setLayout(fault_form)

        # ---------- Status labels ----------
        self.status_label = QLabel("Not connected")
        self.status_label.setWordWrap(True)
        self.id_label = QLabel("")
        self.id_label.setWordWrap(True)
        self.config_label = QLabel("")
        self.config_label.setWordWrap(True)
        self.values_label = QLabel("")
        self.values_label.setStyleSheet("font-family: Consolas, monospace;")

        left = QVBoxLayout()
        for w in (device_group, fault_group, self.status_label,
                  self.id_label, self.config_label, self.values_label):
            left.addWidget(w)
        left.addStretch()

        # ---------- Plots + communication log ----------
        self.acc_plot = pg.PlotWidget(title="Accelerometer (g) - simulated")
        self.gyr_plot = pg.PlotWidget(title="Gyroscope (°/s) - simulated")
        self.acc_curves = self._make_curves(self.acc_plot)
        self.gyr_curves = self._make_curves(self.gyr_plot)
        self.acc_data = [deque(maxlen=HISTORY) for _ in range(3)]
        self.gyr_data = [deque(maxlen=HISTORY) for _ in range(3)]

        log_title = QLabel("Communication log - simulated register transactions "
                           "(not electrical waveforms)")
        self.log_view = QPlainTextEdit()
        self.log_view.setReadOnly(True)
        self.log_view.setMaximumBlockCount(500)
        self.log_view.setMaximumHeight(140)
        self.log_view.setStyleSheet("font-family: Consolas, monospace; font-size: 9pt;")

        right = QVBoxLayout()
        for w in (self.acc_plot, self.gyr_plot, log_title, self.log_view):
            right.addWidget(w)

        root = QHBoxLayout()
        root.addLayout(left, 1)
        root.addLayout(right, 3)
        imu_tab = QWidget()
        imu_tab.setLayout(root)

        # ---------- Tabs ----------
        self.io_panel = IoPanel(self.send)
        tabs = QTabWidget()
        tabs.addTab(imu_tab, "IMU")
        tabs.addTab(self.io_panel, "Analog / Digital I/O")
        self.validation_panel = ValidationPanel(self.send)
        tabs.addTab(self.validation_panel, "Validation")
        self.setCentralWidget(tabs)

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
        self.whoami_button.clicked.connect(lambda: self.send("read_reg", addr=REG_WHO_AM_I))
        self.apply_button.clicked.connect(self.apply_config)
        self.stream_button.toggled.connect(self.on_stream_toggled)
        self.inject_button.clicked.connect(
            lambda: self.send("inject_fault", fault=self.fault_box.currentData()))

        self.poll_timer = QTimer(self)
        self.poll_timer.timeout.connect(self.poll_sample)
        self.log_timer = QTimer(self)
        self.log_timer.timeout.connect(lambda: self.send("get_bus_log"))

        self._set_connected(False)
        self.io_panel.start()

    # ---------- Helpers ----------
    def _combo(self, choices, default):
        box = QComboBox()
        for label, code in choices:
            box.addItem(label, code)      # visible text + hidden value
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
        self.bus_box.setEnabled(not connected)
        for w in (self.whoami_button, self.apply_button,
                  self.stream_button, self.inject_button):
            w.setEnabled(connected)
        if connected:
            self.log_timer.start(LOG_POLL_MS)
        else:
            self.log_timer.stop()
            self.stream_button.setChecked(False)

    def send(self, cmd, **args):
        self.request_requested.emit(cmd, args)

    def append_log(self, text, ok):
        color = "#000000" if ok else "#cc0000"
        self.log_view.appendHtml(f'<span style="color:{color}">{html.escape(text)}</span>')

    def show_id(self, value):
        expected = EXPECTED_WHO_AM_I.get(self.profile)
        if value == expected:
            self.id_label.setText(f"WHO_AM_I = 0x{value:02X}  OK - matches {self.profile}")
            self.id_label.setStyleSheet("color: green;")
        else:
            self.id_label.setText(
                f"WHO_AM_I = 0x{value:02X}  MISMATCH (expected 0x{expected:02X})")
            self.id_label.setStyleSheet("color: red; font-weight: bold;")

    # ---------- Button actions ----------
    def on_connect_clicked(self):
        if self.connected:
            self.stream_button.setChecked(False)
            self.send("disconnect")
        else:
            self.status_label.setText("Connecting...")
            self.status_label.setStyleSheet("")
            self.log_view.clear()
            self.send("connect", profile=self.profile_box.currentText(),
                      bus=self.bus_box.currentData())

    def apply_config(self):
        odr = self.odr_box.currentData()
        self.send("write_reg", addr=REG_CTRL_ACC, value=(odr << 4) | self.acc_fs_box.currentData())
        self.send("write_reg", addr=REG_CTRL_GYR, value=(odr << 4) | self.gyr_fs_box.currentData())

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
        if self.waiting_for_sample:      # don't pile up requests
            return
        self.waiting_for_sample = True
        self.send("read_sample")

    # ---------- Replies from the worker ----------
    @Slot(str, object)
    def on_reply(self, cmd, data):
        if cmd == "run_tests":
            self.validation_panel.handle_reply(cmd, data)
            return
        if cmd in IO_COMMANDS:            # analog/digital I/O -> the I/O tab
            self.io_panel.handle_reply(cmd, data)
            return
        if cmd == "connect":
            self.profile = data["profile"]
            self._set_connected(True)
            self.status_label.setText(f"Connected: {data['backend']}")
            self.show_id(data["who_am_i"])
            self.apply_config()
        elif cmd == "disconnect":
            self._set_connected(False)
            self.status_label.setText("Disconnected")
            self.id_label.setText("")
            self.values_label.setText("")
        elif cmd == "read_reg" and data["addr"] == REG_WHO_AM_I:
            self.show_id(data["value"])
        elif cmd == "write_reg":
            self.config_label.setText(
                f"Last register write: 0x{data['value']:02X} -> reg 0x{data['addr']:02X}")
        elif cmd == "inject_fault":
            self.status_label.setText(f"Fault injected: {data['fault']}")
            self.status_label.setStyleSheet(
                "" if data["fault"] == "none" else "color: #cc6600; font-weight: bold;")
        elif cmd == "get_bus_log":
            for entry in data["entries"]:
                self.append_log(entry["text"], entry["ok"])
        elif cmd == "read_sample":
            self.waiting_for_sample = False
            self.update_plots(data)

    @Slot(str, str)
    def on_failure(self, cmd, message):
        if cmd == "run_tests":
            self.validation_panel.handle_failure(cmd, message)
            return
        if cmd in IO_COMMANDS:
            self.io_panel.handle_failure(cmd, message)
            return
        if cmd == "get_bus_log":
            return                        # not connected any more: ignore quietly
        self.status_label.setText(f"Error in '{cmd}': {message}")
        self.status_label.setStyleSheet("color: red; font-weight: bold;")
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
        self.log_timer.stop()
        self.io_panel.stop()
        self.worker_thread.quit()
        self.worker_thread.wait()
        super().closeEvent(event)


def main():
    app = QApplication(sys.argv)
    window = MainWindow()
    window.showMaximized()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()