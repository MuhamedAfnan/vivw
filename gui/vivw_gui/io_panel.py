# VIVW GUI - Analog / digital I/O panel for the SIMULATED daughterboard.
# Voltage range and channel map are illustrative (read from the daemon).
from collections import deque

import pyqtgraph as pg
from PySide6.QtCore import QTimer
from PySide6.QtWidgets import (QComboBox, QDoubleSpinBox, QFormLayout, QGridLayout,
                               QGroupBox, QHBoxLayout, QLabel, QPlainTextEdit,
                               QPushButton, QScrollArea, QVBoxLayout, QWidget)

# Commands whose replies belong to this panel
IO_COMMANDS = {"signal_info", "adc_read_all", "set_ain_source", "dac_set", "dac_sine",
               "gpio_read", "gpio_write", "gpio_pulse", "gpio_set_input"}

N_AIN = 4
N_GPIO = 8
FIRST_OUTPUT = 4          # GPIO0..3 inputs, GPIO4..7 outputs
IO_POLL_MS = 100          # the GUI samples the board 10 times per second
HISTORY = 300
MONO = "font-family: Consolas, monospace;"


class IoPanel(QWidget):
    def __init__(self, send):
        super().__init__()
        self.send = send                  # function that sends a command to the daemon
        self.vref = 3.3                   # replaced by the daemon's value (signal_info)
        self.waiting_adc = False
        self.waiting_gpio = False
        self.prev_levels = None
        self.t_ain = deque(maxlen=HISTORY)
        self.ain = [deque(maxlen=HISTORY) for _ in range(N_AIN)]
        self.t_gpio = deque(maxlen=HISTORY)
        self.gpio = [deque(maxlen=HISTORY) for _ in range(N_GPIO)]

        # ---------- Analog MONITORING (ADC) ----------
        self.ain_labels = [QLabel(f"AIN{ch}: -") for ch in range(N_AIN)]
        self.src_channel = QComboBox()
        self.src_channel.addItems(["AIN0", "AIN1", "AIN2"])
        self.src_voltage = self._spin(-1.0, 5.0, 1.0, " V")
        src_button = QPushButton("Apply external source voltage")

        mon = QVBoxLayout()
        for lab in self.ain_labels:
            lab.setStyleSheet(MONO)
            mon.addWidget(lab)
        src_form = QFormLayout()
        src_form.addRow("Channel", self.src_channel)
        src_form.addRow("Voltage", self.src_voltage)
        src_form.addRow(src_button)
        mon.addLayout(src_form)
        mon_group = QGroupBox("Analog monitoring (ADC 12-bit)  -  AIN3 = loopback of AOUT0")
        mon_group.setLayout(mon)

        # ---------- Analog FORCING (DAC) ----------
        self.dac_channel = QComboBox()
        self.dac_channel.addItems(["AOUT0", "AOUT1"])
        self.dac_voltage = self._spin(0.0, 3.3, 1.5, " V")
        dc_button = QPushButton("Force DC voltage")
        self.sine_offset = self._spin(0.0, 3.3, 1.65, " V")
        self.sine_amp = self._spin(0.0, 3.3, 1.0, " V")
        self.sine_freq = self._spin(0.05, 5.0, 0.5, " Hz")
        sine_button = QPushButton("Force sine wave")
        self.dac_label = QLabel("")
        self.dac_label.setWordWrap(True)

        dac_form = QFormLayout()
        dac_form.addRow("Output", self.dac_channel)
        dac_form.addRow("DC voltage", self.dac_voltage)
        dac_form.addRow(dc_button)
        dac_form.addRow("Sine offset", self.sine_offset)
        dac_form.addRow("Sine amplitude", self.sine_amp)
        dac_form.addRow("Sine frequency", self.sine_freq)
        dac_form.addRow(sine_button)
        dac_form.addRow(self.dac_label)
        dac_group = QGroupBox("Analog forcing (DAC 12-bit)")
        dac_group.setLayout(dac_form)

        # ---------- Digital monitoring / forcing (GPIO) ----------
        grid = QGridLayout()
        self.leds = []
        for ch in range(N_GPIO):
            if ch >= FIRST_OUTPUT:
                role = "output"
            elif ch == 3:
                role = "input (loopback of GPIO4)"
            else:
                role = "input (external)"
            grid.addWidget(QLabel(f"GPIO{ch}  {role}"), ch, 0)
            led = QLabel(" 0 ")
            led.setStyleSheet("background: #555; color: white;")
            grid.addWidget(led, ch, 1)
            self.leds.append(led)
            if ch >= FIRST_OUTPUT:
                hi = QPushButton("HIGH")
                lo = QPushButton("LOW")
                hi.clicked.connect(lambda _=False, c=ch: self.send("gpio_write", channel=c, level=True))
                lo.clicked.connect(lambda _=False, c=ch: self.send("gpio_write", channel=c, level=False))
                grid.addWidget(hi, ch, 2)
                grid.addWidget(lo, ch, 3)
            elif ch < 3:
                tog = QPushButton("Toggle external level")
                tog.clicked.connect(lambda _=False, c=ch: self.toggle_input(c))
                grid.addWidget(tog, ch, 2, 1, 2)

        self.pulse_channel = QComboBox()
        for ch in range(FIRST_OUTPUT, N_GPIO):
            self.pulse_channel.addItem(f"GPIO{ch}", ch)
        self.pulse_freq = self._spin(0.1, 5.0, 1.0, " Hz")
        self.pulse_duty = self._spin(0.05, 0.95, 0.5, "")
        pulse_button = QPushButton("Start pulses")
        pulse_form = QFormLayout()
        pulse_form.addRow("Pulse output", self.pulse_channel)
        pulse_form.addRow("Frequency", self.pulse_freq)
        pulse_form.addRow("Duty cycle", self.pulse_duty)
        pulse_form.addRow(pulse_button)

        dig = QVBoxLayout()
        dig.addLayout(grid)
        dig.addLayout(pulse_form)
        dig_group = QGroupBox("Digital monitoring / forcing (GPIO)")
        dig_group.setLayout(dig)

        self.status = QLabel("")
        self.status.setWordWrap(True)

        # Left column inside a scroll area (it is tall)
        left_widget = QWidget()
        left = QVBoxLayout(left_widget)
        for w in (mon_group, dac_group, dig_group, self.status):
            left.addWidget(w)
        left.addStretch()
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setWidget(left_widget)

        # ---------- Right column: plots + event log ----------
        self.ain_plot = pg.PlotWidget(title="Analog inputs (V) - simulated, illustrative range")
        self.ain_plot.addLegend()
        self.ain_plot.showGrid(x=True, y=True)
        self.ain_curves = [self.ain_plot.plot(pen=pg.mkPen(c, width=1), name=f"AIN{i}")
                           for i, c in enumerate(["r", "g", "b", "y"])]

        self.gpio_plot = pg.PlotWidget(title="GPIO levels (sampled by the GUI at 10 Hz)")
        self.gpio_plot.showGrid(x=True, y=False)
        self.gpio_plot.setYRange(-0.5, N_GPIO * 1.5)
        self.gpio_plot.getAxis("left").setTicks(
            [[(ch * 1.5 + 0.5, f"GPIO{ch}") for ch in range(N_GPIO)]])
        self.gpio_curves = [self.gpio_plot.plot(pen=pg.mkPen("c", width=1))
                            for _ in range(N_GPIO)]

        self.events = QPlainTextEdit()
        self.events.setReadOnly(True)
        self.events.setMaximumBlockCount(500)
        self.events.setMaximumHeight(140)
        self.events.setStyleSheet(MONO + " font-size: 9pt;")

        right = QVBoxLayout()
        right.addWidget(self.ain_plot)
        right.addWidget(self.gpio_plot)
        right.addWidget(QLabel("Forcing actions and digital transitions"))
        right.addWidget(self.events)

        root = QHBoxLayout(self)
        root.addWidget(scroll, 2)
        root.addLayout(right, 3)

        # ---------- Button wiring ----------
        src_button.clicked.connect(lambda: self.send(
            "set_ain_source", channel=self.src_channel.currentIndex(),
            voltage_v=self.src_voltage.value()))
        dc_button.clicked.connect(lambda: self.send(
            "dac_set", channel=self.dac_channel.currentIndex(),
            voltage_v=self.dac_voltage.value()))
        sine_button.clicked.connect(lambda: self.send(
            "dac_sine", channel=self.dac_channel.currentIndex(),
            offset_v=self.sine_offset.value(), amplitude_v=self.sine_amp.value(),
            freq_hz=self.sine_freq.value()))
        pulse_button.clicked.connect(lambda: self.send(
            "gpio_pulse", channel=self.pulse_channel.currentData(),
            freq_hz=self.pulse_freq.value(), duty=self.pulse_duty.value()))

        self.timer = QTimer(self)
        self.timer.timeout.connect(self.poll)

    # ---------- Helpers ----------
    def _spin(self, low, high, value, suffix):
        spin = QDoubleSpinBox()
        spin.setRange(low, high)
        spin.setDecimals(3)
        spin.setSingleStep(0.1)
        spin.setValue(value)
        spin.setSuffix(suffix)
        return spin

    def log(self, text):
        self.events.appendPlainText(text)

    def toggle_input(self, ch):
        current = self.prev_levels[ch] if self.prev_levels else False
        self.send("gpio_set_input", channel=ch, level=not current)

    # ---------- Polling ----------
    def start(self):
        self.send("signal_info")
        self.timer.start(IO_POLL_MS)

    def stop(self):
        self.timer.stop()

    def poll(self):
        if not self.waiting_adc:
            self.waiting_adc = True
            self.send("adc_read_all")
        if not self.waiting_gpio:
            self.waiting_gpio = True
            self.send("gpio_read")

    # ---------- Replies (called by MainWindow) ----------
    def handle_reply(self, cmd, data):
        if cmd == "signal_info":
            self.vref = data["vref_v"]
            for spin in (self.dac_voltage, self.sine_offset, self.sine_amp):
                spin.setMaximum(self.vref)
            self.ain_plot.setYRange(-0.1, self.vref + 0.1)
            self.status.setText(
                f"Simulated board: 0-{self.vref} V, {data['adc_bits']}-bit ADC/DAC "
                f"({data['note']}). Loopbacks: {', '.join(data['loopbacks'])}")
            self.status.setStyleSheet("")

        elif cmd == "adc_read_all":
            self.waiting_adc = False
            self.t_ain.append(data["t_s"])
            for ch in range(N_AIN):
                v, code = data["ain_v"][ch], data["ain_codes"][ch]
                self.ain[ch].append(v)
                limit = "  (at range limit)" if code in (0, 4095) else ""
                self.ain_labels[ch].setText(f"AIN{ch}: {v:6.3f} V   code {code:4d}{limit}")
                self.ain_curves[ch].setData(list(self.t_ain), list(self.ain[ch]))

        elif cmd == "gpio_read":
            self.waiting_gpio = False
            t, levels = data["t_s"], data["levels"]
            if self.prev_levels is not None:
                for ch, (old, new) in enumerate(zip(self.prev_levels, levels)):
                    if old != new:
                        self.log(f"t={t:8.2f} s   GPIO{ch}  {int(old)} -> {int(new)}")
            self.prev_levels = levels
            self.t_gpio.append(t)
            for ch in range(N_GPIO):
                self.gpio[ch].append(ch * 1.5 + (1.0 if levels[ch] else 0.0))
                self.gpio_curves[ch].setData(list(self.t_gpio), list(self.gpio[ch]))
                self.leds[ch].setText(" 1 " if levels[ch] else " 0 ")
                self.leds[ch].setStyleSheet(
                    "background: #2e7d32; color: white;" if levels[ch]
                    else "background: #555; color: white;")

        elif cmd == "dac_set":
            self.dac_label.setText(
                f"AOUT{data['channel']}: requested {data['requested_v']:.4f} V -> "
                f"code {data['code']} -> output {data['voltage_v']:.4f} V")
            self.log(f"Forced AOUT{data['channel']} = {data['voltage_v']:.4f} V (DC)")
        elif cmd == "dac_sine":
            self.dac_label.setText(
                f"AOUT{data['channel']}: sine {data['offset_v']:.2f} +/- "
                f"{data['amplitude_v']:.2f} V at {data['freq_hz']:.2f} Hz")
            self.log(f"Forced AOUT{data['channel']} = sine wave")
        elif cmd == "gpio_write":
            self.log(f"Forced GPIO{data['channel']} {'HIGH' if data['level'] else 'LOW'}")
        elif cmd == "gpio_pulse":
            self.log(f"Pulses on GPIO{data['channel']}: {data['freq_hz']:.2f} Hz, "
                     f"duty {data['duty']:.2f}")
        elif cmd == "gpio_set_input":
            self.log(f"External level on GPIO{data['channel']} set to {int(data['level'])}")
        elif cmd == "set_ain_source":
            self.log(f"External source on AIN{data['channel']} set to {data['voltage_v']:.3f} V")

    def handle_failure(self, cmd, message):
        if cmd == "adc_read_all":
            self.waiting_adc = False
        elif cmd == "gpio_read":
            self.waiting_gpio = False
        self.status.setText(f"I/O error in '{cmd}': {message}")
        self.status.setStyleSheet("color: red; font-weight: bold;")