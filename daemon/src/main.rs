// main.rs — entry point of the VIVW daemon (software simulation only)

mod protocol;
mod server;
mod imu;        // <-- NEW LINE

const LISTEN_ADDR: &str = "127.0.0.1:7878";

fn main() {
    println!("VIVW daemon — simulation only, no real hardware");

    if let Err(e) = server::run(LISTEN_ADDR) {
        eprintln!("[vivw-daemon] fatal: {e}");
        std::process::exit(1);
    }
}