// validation.rs — automated validation test engine.
// Each run uses a FRESH simulated device (chosen profile, bus, injected fault)
// and a fresh simulated board, so results are deterministic and repeatable.

use serde_json::{json, Value};

use crate::bus::{BusKind, Fault};
use crate::imu::{reg, Profile, Sample};
use crate::signals::{SignalBoard, LOOPBACK_AIN, LOOPBACK_GPIO_IN, LOOPBACK_GPIO_OUT};
use crate::transport::{SimTransport, Transport, TransportError};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Pass,
    Fail,
    Skip,
}

impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Skip => "SKIP",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TestResult {
    pub id: usize,
    pub name: &'static str,
    pub objective: &'static str,
    pub expected: String,
    pub actual: String,
    pub status: Status,
    pub error: Option<String>,
}

/// CTRL value used by the tests: ODR code 4 (104 Hz), full-scale code 0.
const CTRL_104HZ_FS0: u8 = 0x40;

// ---------- Result builders ----------

fn result(
    name: &'static str,
    objective: &'static str,
    expected: impl Into<String>,
    actual: impl Into<String>,
    pass: bool,
) -> TestResult {
    TestResult {
        id: 0,
        name,
        objective,
        expected: expected.into(),
        actual: actual.into(),
        status: if pass { Status::Pass } else { Status::Fail },
        error: None,
    }
}

fn failed_with(
    name: &'static str,
    objective: &'static str,
    expected: impl Into<String>,
    error: String,
) -> TestResult {
    TestResult {
        id: 0,
        name,
        objective,
        expected: expected.into(),
        actual: "operation failed".to_string(),
        status: Status::Fail,
        error: Some(error),
    }
}

fn ok_text(ok: bool) -> &'static str {
    if ok { "OK" } else { "FAILED" }
}

// ---------- Small device helpers (use `?` to stop at the first error) ----------

fn configure(dut: &mut SimTransport) -> Result<(), TransportError> {
    dut.write_reg(reg::CTRL_ACC, CTRL_104HZ_FS0)?;
    dut.write_reg(reg::CTRL_GYR, CTRL_104HZ_FS0)
}

fn write_then_read(dut: &mut SimTransport, addr: u8, value: u8) -> Result<u8, TransportError> {
    dut.write_reg(addr, value)?;
    dut.read_reg(addr)
}

fn two_samples(dut: &mut SimTransport) -> Result<(Sample, Sample), TransportError> {
    configure(dut)?;
    let a = dut.read_sample()?;
    let b = dut.read_sample()?;
    Ok((a, b))
}

fn status_after_sample(dut: &mut SimTransport) -> Result<u8, TransportError> {
    configure(dut)?;
    dut.read_sample()?;
    dut.read_reg(reg::STATUS)
}

// ---------- The 14 tests ----------

fn t_connection(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Device connection",
        "The host can complete a register transaction with the device",
        "WHO_AM_I read completes without bus error",
    );
    match dut.read_reg(reg::WHO_AM_I) {
        Ok(v) => result(n, o, e, format!("transaction completed (value 0x{v:02X})"), true),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_identification(dut: &mut SimTransport, profile: Profile) -> TestResult {
    let (n, o) = ("Device identification", "The device reports the expected identity");
    let expected = profile.who_am_i();
    let e = format!("WHO_AM_I = 0x{expected:02X} ({})", profile.name());
    match dut.read_reg(reg::WHO_AM_I) {
        Ok(v) => result(n, o, e, format!("WHO_AM_I = 0x{v:02X}"), v == expected),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_register_rw(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Register write / read",
        "A written control register reads back identically",
        "CTRL_ACC reads back 0x41",
    );
    match write_then_read(dut, reg::CTRL_ACC, 0x41) {
        Ok(v) => result(n, o, e, format!("CTRL_ACC reads back 0x{v:02X}"), v == 0x41),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_accel_available(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Accelerometer data availability",
        "The accelerometer produces live (changing) data",
        "two consecutive accel samples differ",
    );
    match two_samples(dut) {
        Ok((a, b)) => result(
            n,
            o,
            e,
            format!("Z: {:.4} g then {:.4} g", a.accel_g[2], b.accel_g[2]),
            a.accel_g != b.accel_g,
        ),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_gyro_available(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Gyroscope data availability",
        "The gyroscope produces live (changing) data",
        "two consecutive gyro samples differ",
    );
    match two_samples(dut) {
        Ok((a, b)) => result(
            n,
            o,
            e,
            format!("X: {:.3} dps then {:.3} dps", a.gyro_dps[0], b.gyro_dps[0]),
            a.gyro_dps != b.gyro_dps,
        ),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_odr(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "ODR configuration",
        "Every supported output-data-rate setting can be written and read back",
        "5/5 ODR settings read back correctly",
    );
    let mut bad = Vec::new();
    for code in [1u8, 2, 3, 4, 5] {
        let value = code << 4;
        match write_then_read(dut, reg::CTRL_ACC, value) {
            Ok(v) if v == value => {}
            Ok(v) => bad.push(format!("wrote 0x{value:02X}, read 0x{v:02X}")),
            Err(err) => return failed_with(n, o, e, format!("{err:?}")),
        }
    }
    let actual = if bad.is_empty() {
        "5/5 correct".to_string()
    } else {
        bad.join("; ")
    };
    result(n, o, e, actual, bad.is_empty())
}

fn t_plausibility(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Measurement plausibility",
        "At rest and flat, readings are consistent with gravity and no rotation",
        "mean |ax|,|ay| < 0.05 g, |az - 1| < 0.05 g, |gyro| < 5 dps (50 samples)",
    );
    if let Err(err) = configure(dut) {
        return failed_with(n, o, e, format!("{err:?}"));
    }
    let count = 50;
    let mut sum_a = [0.0; 3];
    let mut sum_g = [0.0; 3];
    for _ in 0..count {
        match dut.read_sample() {
            Ok(s) => {
                for i in 0..3 {
                    sum_a[i] += s.accel_g[i];
                    sum_g[i] += s.gyro_dps[i];
                }
            }
            Err(err) => return failed_with(n, o, e, format!("{err:?}")),
        }
    }
    let a: Vec<f64> = sum_a.iter().map(|v| v / count as f64).collect();
    let g: Vec<f64> = sum_g.iter().map(|v| v / count as f64).collect();
    let pass = a[0].abs() < 0.05
        && a[1].abs() < 0.05
        && (a[2] - 1.0).abs() < 0.05
        && g.iter().all(|v| v.abs() < 5.0);
    result(
        n,
        o,
        e,
        format!(
            "accel [{:.3}, {:.3}, {:.3}] g, gyro [{:.2}, {:.2}, {:.2}] dps",
            a[0], a[1], a[2], g[0], g[1], g[2]
        ),
        pass,
    )
}

fn t_fifo() -> TestResult {
    TestResult {
        id: 0,
        name: "FIFO operation",
        objective: "Samples are buffered by the sensor and read back in order",
        expected: "FIFO fills, reports its level and drains in order".to_string(),
        actual: "not executed".to_string(),
        status: Status::Skip,
        error: Some("FIFO is not modelled in this simulator version (documented extension)".to_string()),
    }
}

fn t_interrupt(dut: &mut SimTransport) -> TestResult {
    let (n, o, e) = (
        "Interrupt event (data-ready)",
        "A new sample raises the data-ready interrupt sources",
        "STATUS = 0x03 (accel + gyro data-ready set, other bits clear)",
    );
    match status_after_sample(dut) {
        Ok(v) => result(n, o, e, format!("STATUS = 0x{v:02X}"), v == 0x03),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_gpio(board: &mut SignalBoard) -> TestResult {
    let high_ok = board.gpio_write(LOOPBACK_GPIO_OUT, true).is_ok()
        && board.gpio_level(LOOPBACK_GPIO_IN, 0.0);
    let low_ok = board.gpio_write(LOOPBACK_GPIO_OUT, false).is_ok()
        && !board.gpio_level(LOOPBACK_GPIO_IN, 0.0);
    result(
        "Digital GPIO forcing",
        "A forced digital output is seen on its loopback input",
        "GPIO4 HIGH -> GPIO3 = 1, GPIO4 LOW -> GPIO3 = 0",
        format!("HIGH check {}, LOW check {}", ok_text(high_ok), ok_text(low_ok)),
        high_ok && low_ok,
    )
}

fn t_analog_input(board: &mut SignalBoard) -> TestResult {
    let (n, o, e) = (
        "Analog input measurement",
        "A known applied voltage is measured within tolerance",
        "1.000 V +/- 10 mV on AIN0",
    );
    match board.set_ain_source(0, 1.0).and_then(|_| board.adc_read(0, 0.0)) {
        Ok((code, v)) => result(n, o, e, format!("{v:.4} V (code {code})"), (v - 1.0).abs() <= 0.010),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_analog_output(board: &mut SignalBoard) -> TestResult {
    let (n, o, e) = (
        "Analog output configuration",
        "A forced DAC voltage is measured back on the loopback ADC input",
        "AIN3 = forced AOUT0 voltage +/- 10 mV",
    );
    let forced = match board.dac_set(0, 2.0) {
        Ok((_, v)) => v,
        Err(err) => return failed_with(n, o, e, format!("{err:?}")),
    };
    match board.adc_read(LOOPBACK_AIN, 0.0) {
        Ok((_, measured)) => result(
            n,
            o,
            e,
            format!("forced {forced:.4} V, measured {measured:.4} V"),
            (measured - forced).abs() <= 0.010,
        ),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

fn t_comm_failure(profile: Profile, bus: BusKind) -> TestResult {
    let (n, o, e) = (
        "Communication failure detection",
        "The platform detects a missing sensor on this bus",
        "missing sensor detected (bus error OR identity mismatch)",
    );
    let mut probe = SimTransport::new(profile, bus);
    probe.inject_fault(Fault::Disconnected);
    let (detected, actual) = match probe.read_reg(reg::WHO_AM_I) {
        Err(err) => (true, format!("detected by the bus: {err:?}")),
        Ok(v) if v != profile.who_am_i() => (
            true,
            format!("no bus error, detected by identity check (WHO_AM_I = 0x{v:02X})"),
        ),
        Ok(v) => (false, format!("NOT detected (WHO_AM_I = 0x{v:02X})")),
    };
    result(n, o, e, actual, detected)
}

fn t_recovery(profile: Profile, bus: BusKind) -> TestResult {
    let (n, o) = (
        "Sensor disconnection recovery",
        "After the sensor is reconnected, communication works again",
    );
    let e = format!("WHO_AM_I = 0x{:02X} after reconnection", profile.who_am_i());
    let mut probe = SimTransport::new(profile, bus);
    probe.inject_fault(Fault::Disconnected);
    let _ = probe.read_reg(reg::WHO_AM_I); // fails or returns garbage
    probe.inject_fault(Fault::None); // sensor reconnected
    match probe.read_reg(reg::WHO_AM_I) {
        Ok(v) => result(n, o, e, format!("WHO_AM_I = 0x{v:02X}"), v == profile.who_am_i()),
        Err(err) => failed_with(n, o, e, format!("{err:?}")),
    }
}

// ---------- Engine ----------

/// Run all tests in a fixed order against a fresh device.
pub fn run_all(profile: Profile, bus: BusKind, fault: Fault) -> Vec<TestResult> {
    let mut dut = SimTransport::new(profile, bus);
    dut.inject_fault(fault);
    let mut board = SignalBoard::new();

    let mut results = vec![
        t_connection(&mut dut),
        t_identification(&mut dut, profile),
        t_register_rw(&mut dut),
        t_accel_available(&mut dut),
        t_gyro_available(&mut dut),
        t_odr(&mut dut),
        t_plausibility(&mut dut),
        t_fifo(),
        t_interrupt(&mut dut),
        t_gpio(&mut board),
        t_analog_input(&mut board),
        t_analog_output(&mut board),
        t_comm_failure(profile, bus),
        t_recovery(profile, bus),
    ];
    for (i, r) in results.iter_mut().enumerate() {
        r.id = i + 1;
    }
    results
}

/// Daemon command: {"profile": "...", "bus": "spi|i2c", "fault": "none|disconnected|bit_flip"}
pub fn run_tests_command(args: &Value) -> Result<Value, String> {
    let profile_name = args.get("profile").and_then(|v| v.as_str()).unwrap_or("SIM-IMU-A");
    let profile = Profile::from_name(profile_name).ok_or(format!("unknown profile '{profile_name}'"))?;
    let bus_name = args.get("bus").and_then(|v| v.as_str()).unwrap_or("spi");
    let bus = BusKind::from_name(bus_name).ok_or(format!("unknown bus '{bus_name}'"))?;
    let fault_name = args.get("fault").and_then(|v| v.as_str()).unwrap_or("none");
    let fault = Fault::from_name(fault_name).ok_or(format!("unknown fault '{fault_name}'"))?;

    let results = run_all(profile, bus, fault);
    let count = |s: Status| results.iter().filter(|r| r.status == s).count();
    let list: Vec<Value> = results
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "name": r.name,
                "objective": r.objective,
                "expected": r.expected,
                "actual": r.actual,
                "status": r.status.name(),
                "error": r.error
            })
        })
        .collect();

    Ok(json!({
        "config": { "profile": profile_name, "bus": bus_name, "fault": fault.name(), "simulated": true },
        "summary": {
            "total": results.len(),
            "pass": count(Status::Pass),
            "fail": count(Status::Fail),
            "skip": count(Status::Skip)
        },
        "results": list
    }))
}

// ---------- Unit tests of the engine itself ----------
#[cfg(test)]
mod tests {
    use super::*;

    fn status_of(results: &[TestResult], id: usize) -> Status {
        results[id - 1].status
    }

    #[test]
    fn healthy_device_passes_all_except_skipped_fifo() {
        let results = run_all(Profile::SimImuA, BusKind::Spi, Fault::None);
        for r in &results {
            if r.id == 8 {
                assert_eq!(r.status, Status::Skip);
            } else {
                assert_eq!(r.status, Status::Pass, "test {} '{}' failed: {}", r.id, r.name, r.actual);
            }
        }
    }

    #[test]
    fn bit_flip_is_caught_by_identification() {
        let results = run_all(Profile::SimImuA, BusKind::Spi, Fault::BitFlip);
        assert_eq!(status_of(&results, 2), Status::Fail);
    }

    #[test]
    fn i2c_disconnection_fails_the_connection_test() {
        let results = run_all(Profile::SimImuA, BusKind::I2c, Fault::Disconnected);
        assert_eq!(status_of(&results, 1), Status::Fail);
        assert!(results[0].error.is_some());
    }

    #[test]
    fn results_are_deterministic() {
        let a = run_all(Profile::SimImuB, BusKind::Spi, Fault::None);
        let b = run_all(Profile::SimImuB, BusKind::Spi, Fault::None);
        let actual_a: Vec<&String> = a.iter().map(|r| &r.actual).collect();
        let actual_b: Vec<&String> = b.iter().map(|r| &r.actual).collect();
        assert_eq!(actual_a, actual_b);
    }
}