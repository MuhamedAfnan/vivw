# Analog and Digital I/O — Monitoring and Forcing

The job description mentions *"surveillance et forçage de signaux analogiques et numériques"*.

| Term | Meaning |
|---|---|
| **Monitoring** | Measuring a signal produced by something else (the IMU, the board). |
| **Forcing** | Imposing a signal on a pin to put the device under test in a known condition. |

Examples on an IMU bench: monitor the INT1 interrupt pin, monitor a supply voltage,
force a chip-select or mode pin, force a supply level to test behaviour near limits.

## Analog

| Concept | Meaning |
|---|---|
| **Analog input** | A pin carrying a continuous voltage. |
| **ADC** | Converts voltage to a number. N bits → codes 0 … 2ᴺ−1. |
| **DAC** | Converts a number to a voltage. |
| **Voltage reference (Vref)** | Voltage that corresponds to full-scale code. Accuracy depends on it. |
| **LSB** | One step = Vref / (2ᴺ − 1). 12-bit, 3.3 V → ≈ 0.8 mV. |
| **Quantization** | Measured value is rounded to the nearest code (error ≤ ½ LSB). |
| **Voltage range** | Signals outside 0…Vref saturate (code 0 or max) — must be detected, and protected against. |
| **Offset** | Constant error added to every reading. |
| **Noise** | Random variation; reduced by averaging or filtering. |
| **Signal conditioning** | Dividers, amplifiers, filters, protection that adapt a real signal to the ADC range. |
| **PWM** | A digital square wave; filtered, it can approximate an analog voltage (cheap DAC). |

**Why an external DAC?** Some microcontrollers have no DAC, or too few channels, too low
resolution or the wrong output range. A daughterboard can add an external DAC driven over
SPI or I²C, plus buffering and range adaptation.

## Digital

| Concept | Notes |
|---|---|
| GPIO input | Reads HIGH/LOW. Pull-up / pull-down resistors define the level when nothing drives the pin. |
| GPIO output | Push-pull (drives both levels) or open-drain (only pulls low, needs pull-up). |
| Logic levels | 1.8 V, 3.3 V… A mismatch needs **level shifting** — common with MEMS sensors running at low voltage. |
| Interrupts | Edge detection (rising/falling) instead of polling. |
| Timers | Generate precise pulses/PWM and timestamp edges. |
| Electrical limits | Maximum current per pin, total per port, series resistors, ESD protection. Never drive an output against another output. |

## What VIVW simulates (illustrative, not a real board)

```
AIN0..AIN2  analog inputs, "external" voltage set by the user, 12-bit ADC with ~2 mV noise
AIN3        loopback of AOUT0
AOUT0..1    12-bit DAC outputs, DC or sine, range 0..Vref (Vref = 3.3 V, illustrative)
GPIO0..2    inputs, "external" level set by the user
GPIO3       input, loopback of GPIO4
GPIO4..7    outputs: HIGH/LOW or pulses (frequency, duty cycle)
```

Behaviours demonstrated: quantization (1.200 V → code 1489), saturation (5 V → code 4095),
out-of-range DAC request rejected, forcing an input pin rejected, loopback verification.

## What real hardware would require

- STM32 ADC (+ DMA), DAC or external DAC, GPIO, timers (see STM32_FUNDAMENTALS.md).
- Daughterboard: conditioning, protection, level shifters, test points, connectors per IMU.
- Instruments to validate the bench itself: oscilloscope (analog shape, timing, noise),
  logic analyser (decode SPI/I²C, check edges), multimeter / precision source for calibration.

**Simulation proves logic, not electrical accuracy.**
