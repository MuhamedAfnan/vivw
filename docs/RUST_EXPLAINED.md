# Rust Explained — Through the VIVW Daemon

## What Rust is

A compiled systems language (like C) with **memory safety and thread safety checked at
compile time**, without a garbage collector. Many C bugs — use-after-free, null
dereference, data races — become **compile errors**.

| | C | Python | Rust |
|---|---|---|---|
| Speed | Native | Interpreted | Native |
| Memory management | Manual | Garbage collector | Ownership, checked by compiler |
| Null | `NULL` pointers | `None` anywhere | `Option<T>`, must be handled |
| Errors | Return codes | Exceptions | `Result<T, E>`, must be handled |
| Thread safety | Programmer's discipline | GIL | Checked (`Send`, `Sync`, `Mutex`) |

## Cargo and project structure

`cargo new daemon` created `Cargo.toml` (name, edition, dependencies) and `src/main.rs`.
`cargo add serde --features derive` and `cargo add serde_json` added dependencies.
`cargo build`, `cargo run`, `cargo test`. Modules: `mod imu;` in `main.rs` includes `imu.rs`;
`use crate::imu::{reg, Profile};` imports names.

## Concepts and where they appear

### Variables and types
`let` is immutable by default; `let mut` to modify. Fixed-size types: `u8` (register value),
`i16` (raw sample), `u64`, `f64`, `usize` (index), `bool`. Arrays `[u8; 32]` (register file).

### Structs and impl
```rust
pub struct VirtualImu { pub profile: Profile, regs: [u8; REG_COUNT], rng: Rng }
impl VirtualImu { pub fn read_reg(&self, addr: u8) -> Result<u8, RegError> { … } }
```
`&self` reads, `&mut self` modifies.

### Enums and match
Rust enums can carry data:
```rust
pub enum RegError { InvalidAddress(u8), ReadOnly(u8) }
pub enum AnalogOut { Dc(f64), Sine { offset_v: f64, amplitude_v: f64, freq_hz: f64 } }
```
`match` must cover every case — the command dispatcher has an `other =>` arm for unknown
commands; removing it does not compile.

### Option and Result
- `Option<Box<dyn Transport>>` — the device may be absent (`None` = not connected).
- `Result<u8, RegError>` — an operation may fail.
- The **`?` operator** returns early on error: `let value = device(state)?.read_reg(addr)?;`
- `impl From<TransportError> for CmdError` lets `?` convert errors automatically.

### Ownership, moves and borrowing
- Each value has one owner. `BufReader::new(stream)` **moves** the socket into the reader;
  `stream` can no longer be used — so we first made a second handle with `try_clone()`
  for writing.
- **Borrowing**: `handle_line(&line, state)` borrows the line read-only (`&`) and the
  state mutably (`&mut`). Only one mutable borrow may exist at a time — no two pieces of
  code can modify the state simultaneously.
- `&str` borrows text; `String` owns it (error messages must outlive the function → `String`).

### Traits
```rust
pub trait Transport: Send {
    fn read_reg(&mut self, addr: u8) -> Result<u8, TransportError>;
    …
}
impl Transport for SimTransport { … }
```
A trait is an interface. `Box<dyn Transport>` stores "any device backend". A future
`UsbStm32Transport` would implement the same trait; the command code would not change.
`Send` promises the type can move between threads; the compiler verifies it.

### Threads, Arc, Mutex
```rust
let state = Arc::new(Mutex::new(DaemonState::new()));
let state = Arc::clone(&state);
thread::spawn(move || handle_client(stream, &state));
let mut guard = state.lock()…;   // released automatically at end of scope
```
`Arc` = shared ownership across threads; `Mutex` = one thread at a time. Forgetting the
lock does not compile.

### Serialization with serde
`#[derive(Deserialize)] struct Request { id: u64, cmd: String, args: Value }` — JSON with a
missing or wrong-typed `id` is rejected with an error, not silently accepted.
`json!({ "accel_g": s.accel_g })` builds responses.

### TCP
`TcpListener::bind("127.0.0.1:7878")`, `listener.incoming()`, `BufReader::lines()` for
newline framing, `write_all` for replies.

### Tests
`#[cfg(test)] mod tests { #[test] fn … }` next to the code; `cargo test` runs all 36.

## Why Rust for this daemon (interview answer)

It runs for hours, talks to hardware, serves several clients and must not crash or corrupt
state. Rust gives C-like performance, forces every error path to be handled (`Result`), and
prevents data races between client threads at compile time.
