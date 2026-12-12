// transport.rs — HARDWARE ABSTRACTION LAYER.
// The daemon talks to "a device" only through the Transport trait.
// Today: SimTransport = software simulation of STM32 + daughterboard + IMU.
// Later: a real implementation would forward these requests to a real STM32
// over the host link (USB, UART... not specified by the job description),
// and the rest of the daemon would not change.

use crate::imu::{Profile, RegError, Sample, VirtualImu};

#[derive(Debug)]
pub enum TransportError {
    Register(RegError),
    // Phase 4 will add bus errors (NACK, timeout) and disconnection.
}

/// What the daemon needs from any device backend.
pub trait Transport {
    fn read_reg(&mut self, addr: u8) -> Result<u8, TransportError>;
    fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), TransportError>;
    fn read_sample(&mut self) -> Result<Sample, TransportError>;
    fn describe(&self) -> String;
}

/// Simulated backend (software only, no electrical behaviour).
pub struct SimTransport {
    imu: VirtualImu,
}

impl SimTransport {
    pub fn new(profile: Profile) -> Self {
        SimTransport { imu: VirtualImu::new(profile) }
    }
}

impl Transport for SimTransport {
    fn read_reg(&mut self, addr: u8) -> Result<u8, TransportError> {
        self.imu.read_reg(addr).map_err(TransportError::Register)
    }

    fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), TransportError> {
        self.imu.write_reg(addr, value).map_err(TransportError::Register)
    }

    fn read_sample(&mut self) -> Result<Sample, TransportError> {
        // Simplification: one fresh sample per request.
        // Real hardware produces samples continuously at the ODR.
        self.imu.step();
        Ok(self.imu.read_sample())
    }

    fn describe(&self) -> String {
        format!("simulated {} (software only)", self.imu.profile.name())
    }
}