// server.rs — TCP listener, JSON Lines framing, command dispatch.
// One thread per client; all clients share ONE DaemonState behind a Mutex.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use serde_json::{json, Value};

use crate::bus::{self, BusError, BusKind, Fault};
use crate::imu::{reg, Profile, RegError};
use crate::protocol::{Request, Response};
use crate::signals::{
    SignalBoard, SignalError, ADC_BITS, DAC_BITS, FIRST_OUTPUT, N_AIN, N_AOUT, N_GPIO,
};
use crate::transport::{SimTransport, Transport, TransportError};

/// What the daemon remembers between requests.
pub struct DaemonState {
    started: Instant,
    requests_handled: u64,
    device: Option<Box<dyn Transport>>, // None = no IMU connected
    // Virtual daughterboard I/O. In a real system these requests would go
    // through the transport to STM32 peripherals; kept separate here for clarity.
    board: SignalBoard,
}

impl DaemonState {
    pub fn new() -> Self {
        DaemonState {
            started: Instant::now(),
            requests_handled: 0,
            device: None,
            board: SignalBoard::new(),
        }
    }
}

/// A command failure: protocol error code + human-readable message.
struct CmdError {
    code: &'static str,
    message: String,
}

impl CmdError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        CmdError { code, message: message.into() }
    }
}

/// Lets `?` turn device errors into protocol errors automatically.
impl From<TransportError> for CmdError {
    fn from(e: TransportError) -> Self {
        match e {
            TransportError::Register(RegError::ReadOnly(a)) => {
                CmdError::new("READ_ONLY", format!("register 0x{a:02X} is read-only"))
            }
            TransportError::Register(RegError::InvalidAddress(a)) => {
                CmdError::new("OUT_OF_RANGE", format!("register 0x{a:02X} does not exist"))
            }
            TransportError::Bus(BusError::Nack) => CmdError::new(
                "BUS_ERROR",
                format!("I2C NACK: no device acknowledged address 0x{:02X}", bus::I2C_ADDR),
            ),
        }
    }
}

/// Same idea for signal (ADC/DAC/GPIO) errors.
impl From<SignalError> for CmdError {
    fn from(e: SignalError) -> Self {
        match e {
            SignalError::BadChannel(c) => {
                CmdError::new("OUT_OF_RANGE", format!("channel {c} does not exist"))
            }
            SignalError::NotAnOutput(c) => {
                CmdError::new("BAD_REQUEST", format!("GPIO{c} is an input and cannot be forced"))
            }
            SignalError::NotAnInput(c) => CmdError::new(
                "BAD_REQUEST",
                format!("GPIO{c} is not an externally driven input"),
            ),
            SignalError::OutOfRange(m) => CmdError::new("OUT_OF_RANGE", m),
        }
    }
}

/// Listen forever. Each client gets its own thread.
pub fn run(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    println!("[vivw-daemon] listening on {addr} (multi-client)");

    let state = Arc::new(Mutex::new(DaemonState::new()));

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let state = Arc::clone(&state);
                thread::spawn(move || {
                    if let Err(e) = handle_client(stream, &state) {
                        eprintln!("[vivw-daemon] client error: {e}");
                    }
                });
            }
            Err(e) => eprintln!("[vivw-daemon] accept failed: {e}"),
        }
    }
    Ok(())
}

/// Read requests line by line until the client disconnects.
fn handle_client(stream: TcpStream, state: &Mutex<DaemonState>) -> std::io::Result<()> {
    let peer = stream.peer_addr()?;
    println!("[vivw-daemon] client connected: {peer}");

    let mut writer = stream.try_clone()?;
    let reader = BufReader::new(stream);

    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = {
            let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            handle_line(&line, &mut guard)
        };

        let mut text = serde_json::to_string(&response)?;
        text.push('\n');
        writer.write_all(text.as_bytes())?;
    }

    println!("[vivw-daemon] client disconnected: {peer}");
    Ok(())
}

/// One line of text in, one Response out. Never crashes on bad input.
fn handle_line(line: &str, state: &mut DaemonState) -> Response {
    let request: Request = match serde_json::from_str(line) {
        Ok(req) => req,
        Err(e) => {
            return Response::failure(0, "BAD_REQUEST", &format!("invalid JSON request: {e}"));
        }
    };

    state.requests_handled += 1;
    let args = &request.args;

    let result = match request.cmd.as_str() {
        // --- daemon ---
        "ping" => Ok(json!({ "reply": "pong" })),
        "get_status" => Ok(status(state)),
        "slow_status" => slow_status(args),
        // --- IMU through the transport ---
        "connect" => connect(state, args),
        "disconnect" => {
            state.device = None;
            Ok(json!({ "connected": false }))
        }
        "read_reg" => read_reg(state, args),
        "write_reg" => write_reg(state, args),
        "read_sample" => read_sample(state),
        "inject_fault" => inject_fault(state, args),
        "get_bus_log" => get_bus_log(state),
        // --- analog / digital I/O of the virtual daughterboard ---
        "signal_info" => Ok(signal_info(state)),
        "adc_read_all" => adc_read_all(state),
        "set_ain_source" => set_ain_source(state, args),
        "dac_set" => dac_set(state, args),
        "dac_sine" => dac_sine(state, args),
        "gpio_read" => Ok(gpio_read(state)),
        "gpio_write" => gpio_write(state, args),
        "gpio_pulse" => gpio_pulse(state, args),
        "gpio_set_input" => gpio_set_input(state, args),
        "run_tests" => crate::validation::run_tests_command(args).map_err(|m| CmdError::new("BAD_REQUEST", m)),
        other => Err(CmdError::new("UNKNOWN_CMD", format!("unknown command '{other}'"))),
    };

    match result {
        Ok(data) => Response::success(request.id, data),
        Err(e) => Response::failure(request.id, e.code, &e.message),
    }
}

// ---------- Daemon commands ----------

fn status(state: &DaemonState) -> Value {
    let backend = match &state.device {
        Some(dev) => dev.describe(),
        None => "none".to_string(),
    };
    json!({
        "daemon": "vivw-daemon",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_s": state.started.elapsed().as_secs_f64(),
        "requests_handled": state.requests_handled,
        "device_connected": state.device.is_some(),
        "backend": backend
    })
}

fn slow_status(args: &Value) -> Result<Value, CmdError> {
    // Note: holds the shared lock while sleeping (other clients wait). Demo only.
    let delay_ms = args.get("delay_ms").and_then(|v| v.as_u64()).unwrap_or(3000);
    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
    Ok(json!({ "slept_ms": delay_ms }))
}

// ---------- IMU commands ----------

fn connect(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let name = args.get("profile").and_then(|v| v.as_str()).unwrap_or("SIM-IMU-A");
    let profile = Profile::from_name(name)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("unknown profile '{name}'")))?;

    let bus_name = args.get("bus").and_then(|v| v.as_str()).unwrap_or("spi");
    let bus = BusKind::from_name(bus_name).ok_or_else(|| {
        CmdError::new("BAD_REQUEST", format!("unknown bus '{bus_name}' (use spi or i2c)"))
    })?;

    let mut dev = SimTransport::new(profile, bus);
    let who_am_i = dev.read_reg(reg::WHO_AM_I)?;
    let id_ok = who_am_i == profile.who_am_i();
    let backend = dev.describe();
    state.device = Some(Box::new(dev));

    Ok(json!({
        "connected": true,
        "profile": name,
        "bus": bus_name,
        "who_am_i": who_am_i,
        "id_ok": id_ok,
        "backend": backend
    }))
}

fn read_reg(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let addr = arg_u8(args, "addr")?;
    let value = device(state)?.read_reg(addr)?;
    Ok(json!({ "addr": addr, "value": value }))
}

fn write_reg(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let addr = arg_u8(args, "addr")?;
    let value = arg_u8(args, "value")?;
    device(state)?.write_reg(addr, value)?;
    Ok(json!({ "addr": addr, "value": value }))
}

fn read_sample(state: &mut DaemonState) -> Result<Value, CmdError> {
    let s = device(state)?.read_sample()?;
    Ok(json!({ "accel_g": s.accel_g, "gyro_dps": s.gyro_dps }))
}

fn inject_fault(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let name = args.get("fault").and_then(|v| v.as_str()).unwrap_or("none");
    let fault = Fault::from_name(name)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("unknown fault '{name}'")))?;
    device(state)?.inject_fault(fault);
    Ok(json!({ "fault": fault.name() }))
}

fn get_bus_log(state: &mut DaemonState) -> Result<Value, CmdError> {
    let entries: Vec<Value> = device(state)?
        .drain_log()
        .into_iter()
        .map(|t| json!({ "seq": t.seq, "text": t.text, "ok": t.ok }))
        .collect();
    Ok(json!({ "entries": entries }))
}

// ---------- Analog / digital I/O commands ----------

fn now_s(state: &DaemonState) -> f64 {
    state.started.elapsed().as_secs_f64()
}

fn signal_info(state: &DaemonState) -> Value {
    json!({
        "simulated": true,
        "note": "illustrative voltage range and channel map, not a real board",
        "vref_v": state.board.vref_v,
        "adc_bits": ADC_BITS,
        "dac_bits": DAC_BITS,
        "analog_inputs": N_AIN,
        "analog_outputs": N_AOUT,
        "gpio_count": N_GPIO,
        "first_output_gpio": FIRST_OUTPUT,
        "loopbacks": ["AOUT0 -> AIN3", "GPIO4 -> GPIO3"]
    })
}

fn adc_read_all(state: &mut DaemonState) -> Result<Value, CmdError> {
    let t = now_s(state);
    let mut codes = Vec::new();
    let mut volts = Vec::new();
    for ch in 0..N_AIN {
        let (code, v) = state.board.adc_read(ch, t)?;
        codes.push(code);
        volts.push(v);
    }
    let aout: Vec<f64> = (0..N_AOUT).map(|ch| state.board.aout_voltage(ch, t)).collect();
    Ok(json!({ "t_s": t, "ain_codes": codes, "ain_v": volts, "aout_v": aout }))
}

fn set_ain_source(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let v = arg_f64(args, "voltage_v")?;
    state.board.set_ain_source(ch, v)?;
    Ok(json!({ "channel": ch, "voltage_v": v }))
}

fn dac_set(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let v = arg_f64(args, "voltage_v")?;
    let (code, actual) = state.board.dac_set(ch, v)?;
    Ok(json!({ "channel": ch, "requested_v": v, "code": code, "voltage_v": actual }))
}

fn dac_sine(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let offset = arg_f64(args, "offset_v")?;
    let amplitude = arg_f64(args, "amplitude_v")?;
    let freq = arg_f64(args, "freq_hz")?;
    state.board.dac_sine(ch, offset, amplitude, freq)?;
    Ok(json!({ "channel": ch, "offset_v": offset, "amplitude_v": amplitude, "freq_hz": freq }))
}

fn gpio_read(state: &DaemonState) -> Value {
    let t = now_s(state);
    let levels = state.board.gpio_levels(t);
    let directions: Vec<&str> = (0..N_GPIO)
        .map(|ch| if ch >= FIRST_OUTPUT { "out" } else { "in" })
        .collect();
    json!({ "t_s": t, "levels": levels, "directions": directions })
}

fn gpio_write(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let level = arg_bool(args, "level")?;
    state.board.gpio_write(ch, level)?;
    Ok(json!({ "channel": ch, "level": level }))
}

fn gpio_pulse(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let freq = arg_f64(args, "freq_hz")?;
    let duty = arg_f64(args, "duty")?;
    state.board.gpio_pulse(ch, freq, duty)?;
    Ok(json!({ "channel": ch, "freq_hz": freq, "duty": duty }))
}

fn gpio_set_input(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let ch = arg_usize(args, "channel")?;
    let level = arg_bool(args, "level")?;
    state.board.gpio_set_input(ch, level)?;
    Ok(json!({ "channel": ch, "level": level }))
}

// ---------- Helpers ----------

/// Borrow the connected device, or fail with NOT_CONNECTED.
fn device(state: &mut DaemonState) -> Result<&mut Box<dyn Transport>, CmdError> {
    state
        .device
        .as_mut()
        .ok_or_else(|| CmdError::new("NOT_CONNECTED", "no device connected"))
}

fn arg_u8(args: &Value, key: &str) -> Result<u8, CmdError> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .filter(|v| *v <= 255)
        .map(|v| v as u8)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("'{key}' must be an integer 0..255")))
}

fn arg_usize(args: &Value, key: &str) -> Result<usize, CmdError> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("'{key}' must be a non-negative integer")))
}

fn arg_f64(args: &Value, key: &str) -> Result<f64, CmdError> {
    args.get(key)
        .and_then(|v| v.as_f64())
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("'{key}' must be a number")))
}

fn arg_bool(args: &Value, key: &str) -> Result<bool, CmdError> {
    args.get(key)
        .and_then(|v| v.as_bool().or_else(|| v.as_u64().map(|n| n != 0)))
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("'{key}' must be true/false or 0/1")))
}

// ---------- Unit tests ----------
#[cfg(test)]
mod tests {
    use super::*;

    fn log_text(state: &mut DaemonState) -> String {
        let resp = handle_line(r#"{"id":99,"cmd":"get_bus_log","args":{}}"#, state);
        resp.data.unwrap()["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["text"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn ping_returns_pong() {
        let mut state = DaemonState::new();
        let resp = handle_line(r#"{"id":7,"cmd":"ping","args":{}}"#, &mut state);
        assert!(resp.ok);
        assert_eq!(resp.id, 7);
        assert_eq!(resp.data.unwrap()["reply"], "pong");
    }

    #[test]
    fn unknown_command_is_rejected() {
        let mut state = DaemonState::new();
        let resp = handle_line(r#"{"id":3,"cmd":"self_destruct"}"#, &mut state);
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "UNKNOWN_CMD");
    }

    #[test]
    fn bad_json_does_not_crash() {
        let mut state = DaemonState::new();
        let resp = handle_line("this is not json", &mut state);
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "BAD_REQUEST");
        assert_eq!(state.requests_handled, 0);
    }

    #[test]
    fn connect_reports_who_am_i() {
        let mut state = DaemonState::new();
        let resp = handle_line(
            r#"{"id":1,"cmd":"connect","args":{"profile":"SIM-IMU-B"}}"#,
            &mut state,
        );
        assert!(resp.ok);
        assert_eq!(resp.data.unwrap()["who_am_i"], 0xB2);
    }

    #[test]
    fn register_access_without_device_is_rejected() {
        let mut state = DaemonState::new();
        let resp = handle_line(r#"{"id":2,"cmd":"read_reg","args":{"addr":0}}"#, &mut state);
        assert_eq!(resp.error.unwrap().code, "NOT_CONNECTED");
    }

    #[test]
    fn writing_read_only_register_is_reported() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{}}"#, &mut state);
        let resp = handle_line(
            r#"{"id":2,"cmd":"write_reg","args":{"addr":0,"value":1}}"#,
            &mut state,
        );
        assert_eq!(resp.error.unwrap().code, "READ_ONLY");
    }

    #[test]
    fn sample_after_enabling_sensor_shows_gravity() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{}}"#, &mut state);
        handle_line(r#"{"id":2,"cmd":"write_reg","args":{"addr":1,"value":64}}"#, &mut state);
        handle_line(r#"{"id":3,"cmd":"write_reg","args":{"addr":2,"value":64}}"#, &mut state);
        let resp = handle_line(r#"{"id":4,"cmd":"read_sample","args":{}}"#, &mut state);
        let data = resp.data.unwrap();
        let z = data["accel_g"][2].as_f64().unwrap();
        assert!((z - 1.0).abs() < 0.1, "Z should be ~1 g, got {z}");
    }

    #[test]
    fn spi_read_sets_the_read_bit() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{"bus":"spi"}}"#, &mut state);
        let log = log_text(&mut state);
        assert!(log.contains("MOSI: 80 00"), "log was: {log}");
    }

    #[test]
    fn i2c_read_shows_start_ack_stop() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{"bus":"i2c"}}"#, &mut state);
        let log = log_text(&mut state);
        assert!(log.contains("START | 54(W) ACK"), "log was: {log}");
        assert!(log.contains("55(R) ACK | A1 NACK | STOP"), "log was: {log}");
    }

    #[test]
    fn i2c_missing_device_gives_bus_error() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{"bus":"i2c"}}"#, &mut state);
        handle_line(r#"{"id":2,"cmd":"inject_fault","args":{"fault":"disconnected"}}"#, &mut state);
        let resp = handle_line(r#"{"id":3,"cmd":"read_reg","args":{"addr":0}}"#, &mut state);
        assert_eq!(resp.error.unwrap().code, "BUS_ERROR");
    }

    #[test]
    fn spi_missing_device_is_silent_but_reads_ff() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{"bus":"spi"}}"#, &mut state);
        handle_line(r#"{"id":2,"cmd":"inject_fault","args":{"fault":"disconnected"}}"#, &mut state);
        let resp = handle_line(r#"{"id":3,"cmd":"read_reg","args":{"addr":0}}"#, &mut state);
        assert!(resp.ok, "SPI cannot detect a missing sensor by itself");
        assert_eq!(resp.data.unwrap()["value"], 0xFF);
    }

    #[test]
    fn bit_flip_corrupts_who_am_i() {
        let mut state = DaemonState::new();
        handle_line(r#"{"id":1,"cmd":"connect","args":{"bus":"spi"}}"#, &mut state);
        handle_line(r#"{"id":2,"cmd":"inject_fault","args":{"fault":"bit_flip"}}"#, &mut state);
        let resp = handle_line(r#"{"id":3,"cmd":"read_reg","args":{"addr":0}}"#, &mut state);
        assert_eq!(resp.data.unwrap()["value"], 0xA1 ^ 0x04);
    }

    #[test]
    fn dac_forcing_is_seen_on_loopback_adc() {
        let mut state = DaemonState::new();
        let r = handle_line(
            r#"{"id":1,"cmd":"dac_set","args":{"channel":0,"voltage_v":2.0}}"#,
            &mut state,
        );
        assert!(r.ok);
        let r = handle_line(r#"{"id":2,"cmd":"adc_read_all","args":{}}"#, &mut state);
        let ain3 = r.data.unwrap()["ain_v"][3].as_f64().unwrap();
        assert!((ain3 - 2.0).abs() < 0.02, "AIN3 = {ain3}");
    }

    #[test]
    fn forcing_an_input_pin_is_rejected() {
        let mut state = DaemonState::new();
        let r = handle_line(
            r#"{"id":1,"cmd":"gpio_write","args":{"channel":1,"level":true}}"#,
            &mut state,
        );
        assert_eq!(r.error.unwrap().code, "BAD_REQUEST");
    }
}