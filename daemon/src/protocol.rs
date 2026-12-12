// protocol.rs — message types for the GUI <-> daemon contract

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Request FROM the GUI, e.g. {"id": 1, "cmd": "ping", "args": {}}
#[derive(Debug, Deserialize)]
pub struct Request {
    pub id: u64,
    pub cmd: String,
    #[serde(default)]
    #[allow(dead_code)] // used from Phase 3
    pub args: Value,
}

/// Error details when a command fails.
#[derive(Debug, Serialize)]
pub struct ErrorInfo {
    pub code: String,
    pub message: String,
}

/// Response TO the GUI. Exactly one of data / error is present.
#[derive(Debug, Serialize)]
pub struct Response {
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorInfo>,
}

impl Response {
    pub fn success(id: u64, data: Value) -> Self {
        Response { id, ok: true, data: Some(data), error: None }
    }

    pub fn failure(id: u64, code: &str, message: &str) -> Self {
        Response {
            id,
            ok: false,
            data: None,
            error: Some(ErrorInfo {
                code: code.to_string(),
                message: message.to_string(),
            }),
        }
    }
}