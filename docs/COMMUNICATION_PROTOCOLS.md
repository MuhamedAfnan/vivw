# Communication Protocols

Two levels of communication exist in an IMU validation platform:

| Level | Between | Typical options |
|---|---|---|
| **Device link** | STM32 ↔ IMU (through the daughterboard) | SPI, I²C, I3C |
| **Host link** | PC ↔ STM32 | USB (e.g. CDC virtual COM port), UART, Ethernet… |

The ST job description does **not** say which host link the real platform uses.

---

## SPI — Serial Peripheral Interface

**Wires:** SCLK (clock, from master), MOSI (master out, slave in), MISO (master in, slave out),
CS/SS (chip select, active low, one per slave).

**Properties:** synchronous, full duplex (a byte goes out while a byte comes in), push-pull
drivers, typically several MHz to tens of MHz, **no acknowledge and no addressing** —
the master selects a device by pulling its CS low.

### Clock polarity and phase

| Mode | CPOL (idle clock) | CPHA (sampling edge) |
|---|---|---|
| 0 | 0 (low) | 0 — sample on first (rising) edge |
| 1 | 0 (low) | 1 — sample on second (falling) edge |
| 2 | 1 (high) | 0 — sample on first (falling) edge |
| 3 | 1 (high) | 1 — sample on second (rising) edge |

Master and slave must use the same mode; the sensor datasheet states which modes it accepts.
A mode mismatch typically gives data shifted by one bit or garbage, while the transfer
"completes" normally.

### Reading one register (common MEMS convention — check the datasheet)

```
CS  ‾‾‾\______________________________/‾‾‾
MOSI     [1 | addr6..0]   [don't care]
MISO     [don't care  ]   [register value]
```

In VIVW: `SPI RD CS low | MOSI: 80 00 | MISO: -- A1 | CS high` (register 0x00, read bit set).

Many sensors also support **auto-increment** burst reads: keep CS low and keep clocking to
read consecutive registers (used for the 12 output bytes).

### Identifying SPI problems

| Symptom | Likely cause |
|---|---|
| Always 0xFF | MISO floating/pulled up, sensor not powered, CS never asserted |
| Always 0x00 | MISO shorted low, wrong pin, sensor in reset |
| Value shifted by one bit | CPOL/CPHA mismatch |
| Occasional wrong bits | Signal integrity: long wires, ringing, too-high clock |
| Device works in I²C mode instead | Some sensors select SPI/I²C via the CS pin level at power-up |

**Key point:** SPI cannot detect a missing device by itself. The application must check
`WHO_AM_I` (demonstrated in VIVW with the `disconnected` fault on SPI).

---

## I²C — Inter-Integrated Circuit

**Wires:** SDA (data), SCL (clock), both **open-drain** with **pull-up resistors**.
Devices only pull lines low; the resistor pulls them high. Pull-up value is a trade-off:
too large → slow rising edges; too small → too much current when low.

**Speeds:** Standard 100 kHz, Fast 400 kHz, Fast-mode Plus 1 MHz (device-dependent).

**Addressing:** 7-bit address; the first byte is `address << 1 | R/W`.

**Conditions:** START = SDA falls while SCL high; STOP = SDA rises while SCL high;
repeated START = START without a STOP before it.

**ACK/NACK:** after every byte, the receiver pulls SDA low (ACK) or leaves it high (NACK).

### Reading one register

```
START | addr+W | ACK | reg | ACK | RESTART | addr+R | ACK | data | NACK | STOP
```

The final NACK is sent by the **master** to say "last byte". In VIVW:
`I2C RD START | 54(W) ACK | 00 ACK | RESTART | 55(R) ACK | A1 NACK | STOP`.

**Key point:** a missing device does not ACK its address → the master sees a NACK
immediately (demonstrated in VIVW: `BUS_ERROR: I2C NACK`).

### Typical I²C problems
Missing pull-ups, wrong address (7-bit vs 8-bit confusion), address conflicts, bus stuck
low after a reset mid-transfer (recover by clocking SCL), clock stretching not supported.

### SPI vs I²C

| | SPI | I²C |
|---|---|---|
| Wires | 4 (+1 CS per device) | 2 shared |
| Speed | Higher | Lower |
| Device selection | CS line | Address byte |
| Acknowledge | None | ACK/NACK per byte |
| Missing device detected by bus? | No | Yes (NACK) |
| Driver type | Push-pull | Open-drain + pull-ups |

---

## I3C — Improved Inter-Integrated Circuit (MIPI)

Documented here as an extension; **not implemented** in VIVW.

- Two wires like I²C (SDA, SCL), but SCL is push-pull and data phases can be push-pull →
  much higher data rates than I²C.
- **Dynamic address assignment:** the controller assigns addresses at start-up (no fixed
  address conflicts).
- **In-band interrupts (IBI):** a target can signal an interrupt over the bus itself, so
  separate interrupt wires are not needed.
- Backward compatible with many legacy I²C target devices on the same bus.
- Relevant for modern MEMS sensors: fewer pins, higher throughput, lower power, interrupts
  without extra GPIOs. A validation platform supporting newer IMUs would need to test it.

---

## UART and USB (host link candidates)

| | UART | USB |
|---|---|---|
| Wires | TX, RX (+GND) | D+, D− (+VBUS, GND) |
| Clock | Asynchronous, agreed baud rate | Host-driven, packet-based |
| Framing | Start bit, 8 data bits, parity, stop bit | Packets, enumeration, device classes |
| On STM32 | USART peripheral, often via a USB-UART bridge | USB device peripheral; CDC class = virtual COM port |
| Throughput | Limited by baud rate | Much higher (Full Speed USB: 12 Mbit/s) |

Both deliver a **byte stream**, so the same framing problem as TCP applies — the reason VIVW
uses newline-terminated messages. Which one ST uses is not specified.
