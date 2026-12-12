# VIVW GUI - Validation tab: run the automated test suite, show PASS/FAIL, export reports.
import csv
import json
from datetime import datetime
from pathlib import Path

from PySide6.QtGui import QColor
from PySide6.QtWidgets import (QAbstractItemView, QComboBox, QHBoxLayout, QHeaderView,
                               QLabel, QPushButton, QTableWidget, QTableWidgetItem,
                               QVBoxLayout, QWidget)

REPORTS_DIR = Path(__file__).resolve().parents[2] / "reports"
COLUMNS = ["#", "Test", "Objective", "Expected", "Actual", "Result", "Error"]
RESULT_COLORS = {"PASS": "#c8e6c9", "FAIL": "#ffcdd2", "SKIP": "#e0e0e0"}


class ValidationPanel(QWidget):
    def __init__(self, send):
        super().__init__()
        self.send = send
        self.last_report = None

        # ---------- Configuration bar ----------
        self.profile_box = QComboBox()
        self.profile_box.addItems(["SIM-IMU-A", "SIM-IMU-B"])
        self.bus_box = QComboBox()
        self.bus_box.addItem("SPI", "spi")
        self.bus_box.addItem("I²C", "i2c")
        self.fault_box = QComboBox()
        for label, code in [("None (healthy)", "none"),
                            ("Sensor disconnected", "disconnected"),
                            ("Bit flip on data", "bit_flip")]:
            self.fault_box.addItem(label, code)

        self.run_button = QPushButton("Run all tests")
        self.csv_button = QPushButton("Export CSV")
        self.json_button = QPushButton("Export JSON")
        self.csv_button.setEnabled(False)
        self.json_button.setEnabled(False)

        bar = QHBoxLayout()
        for label, widget in (("Profile", self.profile_box), ("Bus", self.bus_box),
                              ("Injected fault", self.fault_box)):
            bar.addWidget(QLabel(label))
            bar.addWidget(widget)
        bar.addWidget(self.run_button)
        bar.addStretch()
        bar.addWidget(self.csv_button)
        bar.addWidget(self.json_button)

        # ---------- Summary + results table ----------
        self.summary = QLabel("Choose a configuration and click 'Run all tests'. "
                              "Each run uses a fresh simulated device, so results are repeatable.")
        self.summary.setWordWrap(True)
        self.summary.setStyleSheet("font-size: 11pt;")

        self.table = QTableWidget(0, len(COLUMNS))
        self.table.setHorizontalHeaderLabels(COLUMNS)
        self.table.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
        self.table.setWordWrap(True)
        self.table.verticalHeader().setVisible(False)
        header = self.table.horizontalHeader()
        header.setSectionResizeMode(QHeaderView.ResizeMode.ResizeToContents)
        header.setStretchLastSection(True)

        self.saved_label = QLabel("")

        layout = QVBoxLayout(self)
        layout.addLayout(bar)
        layout.addWidget(self.summary)
        layout.addWidget(self.table)
        layout.addWidget(self.saved_label)

        # ---------- Wiring ----------
        self.run_button.clicked.connect(self.run)
        self.csv_button.clicked.connect(self.export_csv)
        self.json_button.clicked.connect(self.export_json)

    # ---------- Run ----------
    def run(self):
        self.run_button.setEnabled(False)
        self.summary.setText("Running validation suite...")
        self.summary.setStyleSheet("font-size: 11pt;")
        self.send("run_tests",
                  profile=self.profile_box.currentText(),
                  bus=self.bus_box.currentData(),
                  fault=self.fault_box.currentData())

    def handle_reply(self, cmd, data):
        self.run_button.setEnabled(True)
        report = dict(data)
        report["timestamp"] = datetime.now().isoformat(timespec="seconds")
        self.last_report = report

        s, c = report["summary"], report["config"]
        verdict = "DEVICE PASSED" if s["fail"] == 0 else "DEVICE FAILED"
        self.summary.setText(
            f"{verdict}   -   {s['pass']} pass, {s['fail']} fail, {s['skip']} skipped "
            f"(of {s['total']})   |   {c['profile']} on {c['bus'].upper()}, "
            f"injected fault: {c['fault']}   (simulation)")
        color = "#2e7d32" if s["fail"] == 0 else "#c62828"
        self.summary.setStyleSheet(f"font-size: 11pt; font-weight: bold; color: {color};")

        results = report["results"]
        self.table.setRowCount(len(results))
        for row, r in enumerate(results):
            values = [str(r["id"]), r["name"], r["objective"], r["expected"],
                      r["actual"], r["status"], r["error"] or ""]
            for col, text in enumerate(values):
                item = QTableWidgetItem(text)
                if col == 5:
                    item.setBackground(QColor(RESULT_COLORS.get(text, "#ffffff")))
                self.table.setItem(row, col, item)
        self.table.resizeRowsToContents()

        self.csv_button.setEnabled(True)
        self.json_button.setEnabled(True)
        self.saved_label.setText("")

    def handle_failure(self, cmd, message):
        self.run_button.setEnabled(True)
        self.summary.setText(f"Could not run tests: {message}")
        self.summary.setStyleSheet("font-size: 11pt; font-weight: bold; color: #c62828;")

    # ---------- Reports ----------
    def _report_path(self, extension):
        REPORTS_DIR.mkdir(exist_ok=True)
        stamp = datetime.now().strftime("%Y%m%d_%H%M%S")
        return REPORTS_DIR / f"vivw_report_{stamp}.{extension}"

    def export_json(self):
        path = self._report_path("json")
        path.write_text(json.dumps(self.last_report, indent=2), encoding="utf-8")
        self.saved_label.setText(f"JSON report saved: {path}")

    def export_csv(self):
        path = self._report_path("csv")
        r = self.last_report
        with path.open("w", newline="", encoding="utf-8") as f:
            w = csv.writer(f)
            w.writerow(["VIVW validation report (SIMULATION - not real hardware)"])
            w.writerow(["timestamp", r["timestamp"]])
            for key in ("profile", "bus", "fault"):
                w.writerow([key, r["config"][key]])
            s = r["summary"]
            w.writerow(["summary", f"{s['pass']} pass / {s['fail']} fail / "
                                   f"{s['skip']} skip / {s['total']} total"])
            w.writerow([])
            w.writerow(COLUMNS)
            for t in r["results"]:
                w.writerow([t["id"], t["name"], t["objective"], t["expected"],
                            t["actual"], t["status"], t["error"] or ""])
        self.saved_label.setText(f"CSV report saved: {path}")