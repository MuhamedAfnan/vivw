// bus.rs — SIMULATED SPI / I2C at the REGISTER-TRANSACTION level.
// It reproduces the BYTE SEQUENCES exchanged with a sensor and how faults
// appear at that level. It does NOT model electrical waveforms, clock
// timing, CPOL/CPHA edges or voltage levels.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BusKind {
    Spi,
    I2c,
}

impl BusKind {
    pub fn from_name(name: &str) -> Option<BusKind> {
        match name {
            "spi" => Some(BusKind::Spi),
            "i2c" => Some(BusKind::I2c),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            BusKind::Spi => "SPI",
            BusKind::I2c => "I2C",
        }
    }
}

/// Faults that can be injected on the simulated bus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    None,
    Disconnected, // sensor missing
    BitFlip,      // one data bit corrupted on every read (signal integrity)
}

impl Fault {
    pub fn from_name(name: &str) -> Option<Fault> {
        match name {
            "none" => Some(Fault::None),
            "disconnected" => Some(Fault::Disconnected),
            "bit_flip" => Some(Fault::BitFlip),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Fault::None => "none",
            Fault::Disconnected => "disconnected",
            Fault::BitFlip => "bit_flip",
        }
    }
}

#[derive(Debug)]
pub enum BusError {
    Nack, // I2C only: no device acknowledged its address
}

/// 7-bit I2C address of the simulated sensor (invented).
pub const I2C_ADDR: u8 = 0x2A;
/// SPI convention used here: MSB of the first byte = 1 for read, 0 for write.
const SPI_READ_BIT: u8 = 0x80;
/// Bit corrupted by the BitFlip fault.
const FLIP_MASK: u8 = 0x04;
const LOG_LIMIT: usize = 500;

/// One logged bus transaction.
#[derive(Debug, Clone)]
pub struct BusTxn {
    pub seq: u64,
    pub text: String,
    pub ok: bool,
}

pub struct SimBus {
    pub kind: BusKind,
    pub fault: Fault,
    seq: u64,
    log: Vec<BusTxn>,
}

impl SimBus {
    pub fn new(kind: BusKind) -> Self {
        SimBus { kind, fault: Fault::None, seq: 0, log: Vec::new() }
    }

    /// Read one register. `sensor_value` = what a healthy sensor would send.
    pub fn read(&mut self, addr: u8, sensor_value: u8) -> Result<u8, BusError> {
        let bytes = self.transfer_read(addr, &[sensor_value], true)?;
        Ok(bytes[0])
    }

    /// Burst read (e.g. the 12 output bytes). Logged only on failure,
    /// otherwise live streaming would flood the log.
    pub fn read_burst(&mut self, addr: u8, sensor_bytes: &[u8]) -> Result<Vec<u8>, BusError> {
        self.transfer_read(addr, sensor_bytes, false)
    }

    fn transfer_read(&mut self, addr: u8, sensor_bytes: &[u8], log: bool) -> Result<Vec<u8>, BusError> {
        let (kind, fault) = (self.kind, self.fault);

        // What actually reaches the host, after faults:
        let received: Vec<u8> = match fault {
            Fault::None => sensor_bytes.to_vec(),
            Fault::BitFlip => sensor_bytes.iter().map(|b| b ^ FLIP_MASK).collect(),
            Fault::Disconnected => match kind {
                // SPI has no acknowledge: the bus cannot tell the sensor is missing.
                // MISO is typically pulled high, so the host reads 0xFF.
                BusKind::Spi => vec![0xFF; sensor_bytes.len()],
                // I2C: nobody acknowledges the address -> NACK -> error.
                BusKind::I2c => {
                    let w = I2C_ADDR << 1;
                    self.record(
                        format!("RD  START | {w:02X}(W) NACK | STOP   <- no ACK from address 0x{I2C_ADDR:02X}"),
                        false,
                    );
                    return Err(BusError::Nack);
                }
            },
        };

        if log {
            let text = self.read_text(addr, &received);
            self.record(text, true); // the BUS reports success even if data is wrong!
        }
        Ok(received)
    }

    /// Write one register. Ok(true) = sensor received it,
    /// Ok(false) = silently lost (SPI with missing sensor).
    pub fn write(&mut self, addr: u8, value: u8) -> Result<bool, BusError> {
        let (kind, fault) = (self.kind, self.fault);
        let w = I2C_ADDR << 1;

        if kind == BusKind::I2c && fault == Fault::Disconnected {
            self.record(
                format!("WR  START | {w:02X}(W) NACK | STOP   <- no ACK from address 0x{I2C_ADDR:02X}"),
                false,
            );
            return Err(BusError::Nack);
        }

        let text = match kind {
            BusKind::Spi => format!("WR  CS low | MOSI: {:02X} {value:02X} | CS high", addr & !SPI_READ_BIT),
            BusKind::I2c => format!("WR  START | {w:02X}(W) ACK | {addr:02X} ACK | {value:02X} ACK | STOP"),
        };
        self.record(text, true);
        Ok(fault != Fault::Disconnected)
    }

    fn read_text(&self, addr: u8, data: &[u8]) -> String {
        let data_hex = hex(data);
        match self.kind {
            BusKind::Spi => {
                let dummies = hex(&vec![0u8; data.len()]);
                format!(
                    "RD  CS low | MOSI: {:02X} {dummies} | MISO: -- {data_hex} | CS high",
                    addr | SPI_READ_BIT
                )
            }
            BusKind::I2c => {
                let w = I2C_ADDR << 1;
                format!(
                    "RD  START | {w:02X}(W) ACK | {addr:02X} ACK | RESTART | {:02X}(R) ACK | {data_hex} NACK | STOP",
                    w | 1
                )
            }
        }
    }

    fn record(&mut self, text: String, ok: bool) {
        self.seq += 1;
        let line = format!("{} {}", self.kind.name(), text);
        self.log.push(BusTxn { seq: self.seq, text: line, ok });
        if self.log.len() > LOG_LIMIT {
            self.log.remove(0);
        }
    }

    /// Return the log and clear it.
    pub fn drain_log(&mut self) -> Vec<BusTxn> {
        std::mem::take(&mut self.log)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}