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
use crate::transport::{SimTransport, Transport, TransportError};

/// What the daemon remembers between requests.
pub struct DaemonState {
    started: Instant,
    requests_handled: u64,
    device: Option<Box<dyn Transport>>, // None = no device connected
}

impl DaemonState {
    pub fn new() -> Self {
        DaemonState { started: Instant::now(), requests_handled: 0, device: None }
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

/// Listen forever. Each client gets its own thread.
pub fn run(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    println!("[vivw-daemon] listening on {addr} (multi-client)");

    // Arc = shared ownership between threads; Mutex = one thread at a time.
    let state = Arc::new(Mutex::new(DaemonState::new()));

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let state = Arc::clone(&state); // one more owner, for the new thread
                thread::spawn(move || {
                    // `move`: this thread now owns `stream` and its `state` handle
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

        // Lock the shared state ONLY while handling this one request.
        // The lock is released automatically at the end of this block.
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

    let result = match request.cmd.as_str() {
        "ping" => Ok(json!({ "reply": "pong" })),
        "get_status" => Ok(status(state)),
        "slow_status" => slow_status(&request.args),
        "connect" => connect(state, &request.args),
        "disconnect" => {
            state.device = None;
            Ok(json!({ "connected": false }))
        }
        "read_reg" => read_reg(state, &request.args),
        "write_reg" => write_reg(state, &request.args),
        "read_sample" => read_sample(state),
        "inject_fault" => inject_fault(state, &request.args),
        "get_bus_log" => get_bus_log(state),
        other => Err(CmdError::new("UNKNOWN_CMD", format!("unknown command '{other}'"))),
    };

    match result {
        Ok(data) => Response::success(request.id, data),
        Err(e) => Response::failure(request.id, e.code, &e.message),
    }
}

// ---------- Command implementations ----------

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

fn connect(state: &mut DaemonState, args: &Value) -> Result<Value, CmdError> {
    let name = args.get("profile").and_then(|v| v.as_str()).unwrap_or("SIM-IMU-A");
    let profile = Profile::from_name(name)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("unknown profile '{name}'")))?;

    let bus_name = args.get("bus").and_then(|v| v.as_str()).unwrap_or("spi");
    let bus = BusKind::from_name(bus_name).ok_or_else(|| {
        CmdError::new("BAD_REQUEST", format!("unknown bus '{bus_name}' (use spi or i2c)"))
    })?;

    let mut dev = SimTransport::new(profile, bus);
    let who_am_i = dev.read_reg(reg::WHO_AM_I)?; // identify the device first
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

// ---------- Helpers ----------

/// Borrow the connected device, or fail with NOT_CONNECTED.
fn device(state: &mut DaemonState) -> Result<&mut Box<dyn Transport>, CmdError> {
    state
        .device
        .as_mut()
        .ok_or_else(|| CmdError::new("NOT_CONNECTED", "no device connected"))
}

/// Read an integer argument that must fit in one byte (0..=255).
fn arg_u8(args: &Value, key: &str) -> Result<u8, CmdError> {
    args.get(key)
        .and_then(|v| v.as_u64())
        .filter(|v| *v <= 255)
        .map(|v| v as u8)
        .ok_or_else(|| CmdError::new("BAD_REQUEST", format!("'{key}' must be an integer 0..255")))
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
}