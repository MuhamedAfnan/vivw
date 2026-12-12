// server.rs — TCP listener, JSON Lines framing, command dispatch

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use serde_json::json;

use crate::protocol::{Request, Response};

/// What the daemon remembers between requests.
pub struct DaemonState {
    started: Instant,
    requests_handled: u64,
}

impl DaemonState {
    pub fn new() -> Self {
        DaemonState { started: Instant::now(), requests_handled: 0 }
    }
}

/// Listen forever. One client at a time (enough for one GUI).
pub fn run(addr: &str) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    println!("[vivw-daemon] listening on {addr}");

    let mut state = DaemonState::new();

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                if let Err(e) = handle_client(stream, &mut state) {
                    eprintln!("[vivw-daemon] client error: {e}");
                }
            }
            Err(e) => eprintln!("[vivw-daemon] accept failed: {e}"),
        }
    }
    Ok(())
}

/// Read requests line by line until the client disconnects.
fn handle_client(stream: TcpStream, state: &mut DaemonState) -> std::io::Result<()> {
    let peer = stream.peer_addr()?;
    println!("[vivw-daemon] client connected: {peer}");

    let mut writer = stream.try_clone()?; // second handle, for writing
    let reader = BufReader::new(stream);  // stream is moved into the reader

    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = handle_line(&line, state);

        let mut text = serde_json::to_string(&response)?;
        text.push('\n'); // JSON Lines: newline ends the message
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

    match request.cmd.as_str() {
        "ping" => Response::success(request.id, json!({ "reply": "pong" })),

        "get_status" => Response::success(
            request.id,
            json!({
                "daemon": "vivw-daemon",
                "version": env!("CARGO_PKG_VERSION"),
                "uptime_s": state.started.elapsed().as_secs_f64(),
                "requests_handled": state.requests_handled,
                "device_connected": false,
                "backend": "none (simulator arrives in Phase 3)"
            }),
        ),

        other => Response::failure(
            request.id,
            "UNKNOWN_CMD",
            &format!("unknown command '{other}'"),
        ),
    }
}