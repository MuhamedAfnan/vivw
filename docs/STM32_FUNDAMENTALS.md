# STM32 Fundamentals — What Real Firmware Would Need

This project contains **no STM32 firmware**. This document describes what a real
implementation would involve. No specific STM32 part number, pinout or daughterboard
schematic is assumed, because the job description does not give them.

## Tools

| Tool | Role |
|---|---|
| **STM32CubeMX** | Graphical configuration: pin assignment, clock tree, peripherals; generates initialization code. |
| **STM32CubeIDE** | Eclipse-based IDE: CubeMX integrated, GCC toolchain, debugger (ST-LINK). |
| **HAL** (Hardware Abstraction Layer) | Portable, higher-level drivers (`HAL_SPI_TransmitReceive`, `HAL_I2C_Mem_Read`). Easier, more overhead. |
| **LL** (Low-Layer) drivers | Thin register-level functions. Faster, more control, less portable. |
| ST-LINK | Programming and debugging (breakpoints, register views). |

## Peripherals used by a validation platform

| Need | STM32 peripheral | Notes |
|---|---|---|
| Talk to the IMU | **SPI** and/or **I²C** (I3C on some newer families) | Clock speed, mode, pins chosen per daughterboard |
| Digital monitoring | **GPIO input**, **EXTI** (edge interrupts) | IMU interrupt pins INT1/INT2 |
| Digital forcing | **GPIO output** (push-pull / open-drain) | Drive strength and voltage limits |
| Pulses / PWM | **Timers** (output compare, PWM mode) | Precise frequency and duty cycle |
| Timestamps | Timer input capture, SysTick | Measure edges and intervals |
| Analog monitoring | **ADC** | Resolution, sampling time, reference |
| Analog forcing | **DAC** if available, otherwise an **external DAC** over SPI/I²C | Not every STM32 has a DAC, or enough channels/range |
| High-rate data | **DMA** | Moves ADC/SPI data to memory without CPU load |
| Host link | **USB device** (e.g. CDC class) or **USART** | Not specified for ST's platform |

## Interrupts and DMA in practice

- The IMU's data-ready pin triggers an **EXTI interrupt** → the ISR starts an SPI burst
  read with **DMA** → DMA-complete callback queues the sample for the host.
- ISRs stay short: set a flag or push to a buffer; do the work in the main loop or an RTOS task.

## Likely firmware architecture

```
┌────────────────────────────────────────────────────────────┐
│ Host link driver (USB CDC or UART + DMA)                   │
│   └─ framing (e.g. length + CRC, or COBS, or line-based)   │
├────────────────────────────────────────────────────────────┤
│ Command dispatcher: read_reg, write_reg, stream, gpio, adc │
├──────────────┬───────────────┬─────────────────────────────┤
│ Bus layer    │ Signal layer  │ Streaming layer             │
│ SPI/I2C/I3C  │ ADC/DAC/GPIO/ │ IMU INT → DMA → ring buffer │
│ per IMU      │ timers        │ → host                      │
├──────────────┴───────────────┴─────────────────────────────┤
│ Board support: pins and config per daughterboard variant   │
├────────────────────────────────────────────────────────────┤
│ HAL / LL drivers, clock config (CubeMX-generated)          │
└────────────────────────────────────────────────────────────┘
```

Design ideas: one board-description table per daughterboard (which bus, which pins, which
voltage), so supporting a new IMU variant is mostly configuration; timeouts and error codes
on every bus transaction; a watchdog.

## ESP32 vs STM32 (from my experience)

| | ESP32 (what I used) | STM32 (to learn) |
|---|---|---|
| Typical use | Wi-Fi/Bluetooth IoT | General MCU, wide family range |
| Tooling | Arduino / ESP-IDF | CubeMX + CubeIDE, HAL/LL |
| Concepts shared | GPIO, I²C, SPI, UART, ADC, interrupts, timers | Same concepts, different APIs and configuration style |
