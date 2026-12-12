// signals.rs — SIMULATED analog & digital I/O of a virtual daughterboard.
// Voltage range, resolution, channel count and loopback wiring are
// ILLUSTRATIVE choices. They do not describe the real ST platform,
// any real daughterboard or any specific STM32 device.

use std::f64::consts::PI;

pub const ADC_BITS: u32 = 12;
pub const DAC_BITS: u32 = 12;
pub const DEFAULT_VREF_V: f64 = 3.3; // illustrative full-scale voltage
pub const N_AIN: usize = 4; // AIN0..AIN3 ; AIN3 is wired (in simulation) to AOUT0
pub const N_AOUT: usize = 2; // AOUT0..AOUT1
pub const N_GPIO: usize = 8; // GPIO0..3 inputs, GPIO4..7 outputs ; GPIO3 is wired to GPIO4
pub const FIRST_OUTPUT: usize = 4;
pub const LOOPBACK_AIN: usize = 3;
pub const LOOPBACK_GPIO_IN: usize = 3;
pub const LOOPBACK_GPIO_OUT: usize = 4;
const ADC_NOISE_V: f64 = 0.002; // illustrative input noise (standard deviation)

/// What an analog output is currently forcing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnalogOut {
    Dc(f64),
    Sine { offset_v: f64, amplitude_v: f64, freq_hz: f64 },
}

/// What a digital output is currently forcing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DigitalOut {
    Level(bool),
    Pulse { freq_hz: f64, duty: f64 },
}

#[derive(Debug, PartialEq)]
pub enum SignalError {
    BadChannel(usize),
    NotAnOutput(usize),
    NotAnInput(usize),
    OutOfRange(String),
}

pub struct SignalBoard {
    pub vref_v: f64,
    ain_source_v: [f64; N_AIN],      // "external" voltages applied to the inputs
    aout: [AnalogOut; N_AOUT],       // what each DAC output is doing
    gpio_in_ext: [bool; N_GPIO],     // "external" levels on input pins
    gpio_out: [DigitalOut; N_GPIO],  // only indices >= FIRST_OUTPUT are used
    rng: u64,
}

impl SignalBoard {
    pub fn new() -> Self {
        SignalBoard {
            vref_v: DEFAULT_VREF_V,
            ain_source_v: [1.20, 2.50, 0.80, 0.0],
            aout: [AnalogOut::Dc(0.0); N_AOUT],
            gpio_in_ext: [false; N_GPIO],
            gpio_out: [DigitalOut::Level(false); N_GPIO],
            rng: 0x5EED_2026,
        }
    }

    // ===== Analog FORCING (DAC outputs) =====

    /// Force a DC voltage. Returns (DAC code, voltage actually produced).
    pub fn dac_set(&mut self, ch: usize, volts: f64) -> Result<(u32, f64), SignalError> {
        if ch >= N_AOUT {
            return Err(SignalError::BadChannel(ch));
        }
        if !(0.0..=self.vref_v).contains(&volts) {
            return Err(SignalError::OutOfRange(format!(
                "{volts} V is outside 0..{} V",
                self.vref_v
            )));
        }
        let code = volts_to_code(volts, self.vref_v, DAC_BITS);
        let actual = code_to_volts(code, self.vref_v, DAC_BITS);
        self.aout[ch] = AnalogOut::Dc(actual);
        Ok((code, actual))
    }

    /// Force a sine wave. The whole waveform must stay inside 0..vref.
    pub fn dac_sine(
        &mut self,
        ch: usize,
        offset_v: f64,
        amplitude_v: f64,
        freq_hz: f64,
    ) -> Result<(), SignalError> {
        if ch >= N_AOUT {
            return Err(SignalError::BadChannel(ch));
        }
        if amplitude_v < 0.0 || offset_v - amplitude_v < 0.0 || offset_v + amplitude_v > self.vref_v {
            return Err(SignalError::OutOfRange(format!(
                "sine {offset_v} +/- {amplitude_v} V leaves 0..{} V",
                self.vref_v
            )));
        }
        if !(freq_hz > 0.0) {
            return Err(SignalError::OutOfRange("frequency must be > 0".to_string()));
        }
        self.aout[ch] = AnalogOut::Sine { offset_v, amplitude_v, freq_hz };
        Ok(())
    }

    /// Voltage present on an analog output at time t (seconds).
    pub fn aout_voltage(&self, ch: usize, t: f64) -> f64 {
        match self.aout[ch] {
            AnalogOut::Dc(v) => v,
            AnalogOut::Sine { offset_v, amplitude_v, freq_hz } => {
                let ideal = offset_v + amplitude_v * (2.0 * PI * freq_hz * t).sin();
                code_to_volts(volts_to_code(ideal, self.vref_v, DAC_BITS), self.vref_v, DAC_BITS)
            }
        }
    }

    // ===== Analog MONITORING (ADC inputs) =====

    /// Simulate an external voltage applied to an input (e.g. by the device under test).
    pub fn set_ain_source(&mut self, ch: usize, volts: f64) -> Result<(), SignalError> {
        if ch >= N_AIN {
            return Err(SignalError::BadChannel(ch));
        }
        if ch == LOOPBACK_AIN {
            return Err(SignalError::OutOfRange(format!("AIN{ch} is wired to AOUT0 (loopback)")));
        }
        self.ain_source_v[ch] = volts;
        Ok(())
    }

    /// Convert one analog input. Returns (ADC code, measured voltage).
    pub fn adc_read(&mut self, ch: usize, t: f64) -> Result<(u32, f64), SignalError> {
        if ch >= N_AIN {
            return Err(SignalError::BadChannel(ch));
        }
        let true_v = if ch == LOOPBACK_AIN {
            self.aout_voltage(0, t)
        } else {
            self.ain_source_v[ch]
        };
        let noisy = true_v + ADC_NOISE_V * self.gaussian();
        let code = volts_to_code(noisy, self.vref_v, ADC_BITS); // saturates outside 0..vref
        Ok((code, code_to_volts(code, self.vref_v, ADC_BITS)))
    }

    // ===== Digital FORCING (GPIO outputs) =====

    pub fn gpio_write(&mut self, ch: usize, level: bool) -> Result<(), SignalError> {
        self.check_output(ch)?;
        self.gpio_out[ch] = DigitalOut::Level(level);
        Ok(())
    }

    pub fn gpio_pulse(&mut self, ch: usize, freq_hz: f64, duty: f64) -> Result<(), SignalError> {
        self.check_output(ch)?;
        if !(freq_hz > 0.0) || !(duty > 0.0 && duty < 1.0) {
            return Err(SignalError::OutOfRange("need freq_hz > 0 and 0 < duty < 1".to_string()));
        }
        self.gpio_out[ch] = DigitalOut::Pulse { freq_hz, duty };
        Ok(())
    }

    // ===== Digital MONITORING (GPIO inputs) =====

    pub fn gpio_set_input(&mut self, ch: usize, level: bool) -> Result<(), SignalError> {
        if ch >= N_GPIO {
            return Err(SignalError::BadChannel(ch));
        }
        if ch >= FIRST_OUTPUT || ch == LOOPBACK_GPIO_IN {
            return Err(SignalError::NotAnInput(ch));
        }
        self.gpio_in_ext[ch] = level;
        Ok(())
    }

    /// Logic level of any GPIO at time t.
    pub fn gpio_level(&self, ch: usize, t: f64) -> bool {
        if ch >= FIRST_OUTPUT {
            match self.gpio_out[ch] {
                DigitalOut::Level(l) => l,
                DigitalOut::Pulse { freq_hz, duty } => (t * freq_hz).fract() < duty,
            }
        } else if ch == LOOPBACK_GPIO_IN {
            self.gpio_level(LOOPBACK_GPIO_OUT, t)
        } else {
            self.gpio_in_ext[ch]
        }
    }

    pub fn gpio_levels(&self, t: f64) -> [bool; N_GPIO] {
        let mut levels = [false; N_GPIO];
        for (ch, level) in levels.iter_mut().enumerate() {
            *level = self.gpio_level(ch, t);
        }
        levels
    }

    fn check_output(&self, ch: usize) -> Result<(), SignalError> {
        if ch >= N_GPIO {
            Err(SignalError::BadChannel(ch))
        } else if ch < FIRST_OUTPUT {
            Err(SignalError::NotAnOutput(ch))
        } else {
            Ok(())
        }
    }

    /// Approximately normal(0,1) noise, deterministic (xorshift64).
    fn gaussian(&mut self) -> f64 {
        let mut sum = 0.0;
        for _ in 0..12 {
            let mut x = self.rng;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.rng = x;
            sum += (x >> 11) as f64 / (1u64 << 53) as f64;
        }
        sum - 6.0
    }
}

/// Voltage -> converter code (clamped = saturation).
pub fn volts_to_code(volts: f64, vref: f64, bits: u32) -> u32 {
    let max = ((1u32 << bits) - 1) as f64;
    (volts / vref * max).round().clamp(0.0, max) as u32
}

/// Converter code -> voltage.
pub fn code_to_volts(code: u32, vref: f64, bits: u32) -> f64 {
    let max = ((1u32 << bits) - 1) as f64;
    code as f64 / max * vref
}

// ---------- Unit tests ----------
#[cfg(test)]
mod tests {
    use super::*;

    const LSB: f64 = DEFAULT_VREF_V / 4095.0;

    #[test]
    fn conversion_is_quantized_to_12_bits() {
        let v = code_to_volts(volts_to_code(1.0, 3.3, 12), 3.3, 12);
        assert!((v - 1.0).abs() <= LSB / 2.0 + 1e-12);
        assert_eq!(volts_to_code(3.3, 3.3, 12), 4095);
    }

    #[test]
    fn adc_saturates_outside_range() {
        assert_eq!(volts_to_code(5.0, 3.3, 12), 4095);
        assert_eq!(volts_to_code(-1.0, 3.3, 12), 0);
    }

    #[test]
    fn monitored_input_follows_external_source() {
        let mut b = SignalBoard::new();
        b.set_ain_source(1, 2.0).unwrap();
        let (_, v) = b.adc_read(1, 0.0).unwrap();
        assert!((v - 2.0).abs() < 0.02, "measured {v}");
    }

    #[test]
    fn forced_dac_voltage_is_measured_through_loopback() {
        let mut b = SignalBoard::new();
        let (_, actual) = b.dac_set(0, 1.5).unwrap();
        let (_, measured) = b.adc_read(LOOPBACK_AIN, 0.0).unwrap();
        assert!((measured - actual).abs() < 0.02, "forced {actual}, measured {measured}");
    }

    #[test]
    fn dac_rejects_voltage_outside_range() {
        let mut b = SignalBoard::new();
        assert!(matches!(b.dac_set(0, 4.0), Err(SignalError::OutOfRange(_))));
    }

    #[test]
    fn gpio_output_drives_loopback_input() {
        let mut b = SignalBoard::new();
        b.gpio_write(LOOPBACK_GPIO_OUT, true).unwrap();
        assert!(b.gpio_level(LOOPBACK_GPIO_IN, 0.0));
        b.gpio_write(LOOPBACK_GPIO_OUT, false).unwrap();
        assert!(!b.gpio_level(LOOPBACK_GPIO_IN, 0.0));
    }

    #[test]
    fn input_pins_cannot_be_forced() {
        let mut b = SignalBoard::new();
        assert_eq!(b.gpio_write(0, true), Err(SignalError::NotAnOutput(0)));
    }

    #[test]
    fn pulse_has_requested_duty_cycle() {
        let mut b = SignalBoard::new();
        b.gpio_pulse(5, 10.0, 0.25).unwrap();
        let n = 10_000;
        let high = (0..n).filter(|i| b.gpio_level(5, *i as f64 / n as f64)).count();
        let duty = high as f64 / n as f64;
        assert!((duty - 0.25).abs() < 0.01, "duty = {duty}");
    }
}