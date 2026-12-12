# Hardware Translation — From Simulation to a Real Bench

## What stays the same

| Layer | Why it survives |
|---|---|
| GUI (all tabs) | Only speaks the JSON protocol |
| Protocol (PROTOCOL.md) | Hardware-independent commands and units |
| Server, command dispatch, error codes | Work on the `Transport` trait |
| Validation engine logic | Same tests; tolerances adjusted to datasheets |

## What gets replaced

| Simulation | Real equivalent |
|---|---|
| `SimTransport` | e.g. `Stm32Transport` implementing the same `Transport` trait, sending framed commands over the host link (USB CDC or UART — to be confirmed) |
| `bus.rs` byte simulation | STM32 SPI/I²C/I3C peripherals; real transactions observed with a logic analyser |
| `imu.rs` | The physical IMU on its daughterboard |
| `signals.rs` | STM32 ADC/DAC/GPIO/timers + daughterboard conditioning, external DAC if needed |
| Injected faults | Real failure cases: unplugged board, wrong supply, noisy wiring; plus firmware-side injection |

## Migration steps

1. **Define the host-link framing** (e.g. length + CRC) and a command set mirroring PROTOCOL.md.
2. **Firmware milestone 1:** host link echo; then `read_reg`/`write_reg` over SPI to one IMU;
   verify WHO_AM_I and the waveform on a logic analyser.
3. **Rust:** add a serial-port dependency, implement `Stm32Transport`, select backend with a
   command-line option (`--backend sim|stm32`). Keep the simulator for CI and offline work.
4. **Streaming:** IMU data-ready interrupt → DMA burst read → buffered frames to the PC;
   daemon pushes `sample` events to the GUI instead of polling.
5. **Signals:** map ADC/DAC/GPIO channels to the daughterboard's real pins via a per-board
   configuration file.
6. **Daughterboards:** one per IMU variant — connector, supply and level shifting matching
   the IMU's voltage, decoupling, test points, protection on forced lines. The configuration
   file tells firmware and daemon which bus and pins each variant uses.
7. **Validation:** replace illustrative tolerances with datasheet limits; add timing checks;
   validate the bench itself first with loopbacks and instruments.

## What I would ask before starting
Which IMU variants and interfaces, which STM32 family, which host link, which instruments
(scope, logic analyser), required sample rates, and who owns the daughterboard design.

## Honest boundary
This project validates architecture and test logic. It proves nothing about signal
integrity, timing margins, noise, power or PCB design — those require real hardware.
