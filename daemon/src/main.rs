// main.rs — entry point of the VIVW daemon (software simulation only)

mod bus;
mod imu;
mod protocol;
mod server;
mod signals;
mod transport;
mod validation;

const LISTEN_ADDR: &str = "127.0.0.1:7878";

fn main() {
    println!("VIVW daemon — simulation only, no real hardware");

    if let Err(e) = server::run(LISTEN_ADDR) {
        eprintln!("[vivw-daemon] fatal: {e}");
        std::process::exit(1);
    }
}