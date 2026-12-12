"""VIVW GUI — Phase 2 step 2: one window, one button, one label."""
import sys

from PySide6.QtWidgets import (QApplication, QLabel, QMainWindow,
                               QPushButton, QVBoxLayout, QWidget)

from vivw_gui.daemon_client import DaemonClient, DaemonError


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle("VIVW — Virtual IMU Validation Workbench (simulation)")
        self.resize(520, 180)
        self.client = DaemonClient()

        # Widgets
        self.status_button = QPushButton("Get daemon status")
        self.status_label = QLabel("Not connected")

        # Layout: stack widgets vertically
        layout = QVBoxLayout()
        layout.addWidget(self.status_button)
        layout.addWidget(self.status_label)
        central = QWidget()
        central.setLayout(layout)
        self.setCentralWidget(central)

        # SIGNAL -> SLOT: when the button emits 'clicked', call our method
        self.status_button.clicked.connect(self.on_status_clicked)

    def on_status_clicked(self):
        """Slot: runs when the button is clicked."""
        try:
            data = self.client.request("get_status")
        except DaemonError as e:
            self.status_label.setText(f"Error: {e}")
            return
        self.status_label.setText(
            f"Daemon {data['version']} OK  |  uptime {data['uptime_s']:.1f} s  |  "
            f"requests {data['requests_handled']}")


def main():
    app = QApplication(sys.argv)   # one per program: owns the event loop
    window = MainWindow()
    window.show()
    sys.exit(app.exec())           # start the event loop (runs until window closes)


if __name__ == "__main__":
    main()
