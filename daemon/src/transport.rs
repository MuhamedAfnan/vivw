// transport.rs — HARDWARE ABSTRACTION LAYER.
// The daemon talks to "a device" only through the Transport trait.
// Today: SimTransport = software simulation of STM32 + bus + IMU.
// Later: a real implementation would forward these requests to a real STM32
// over the host link (USB, UART... not specified by the job description).

use crate::bus::{BusError, BusKind, BusTxn, Fault, SimBus};
use crate::imu::{from_raw, reg, Profile, RegError, Sample, VirtualImu};

#[derive(Debug)]
pub enum TransportError {
    Register(RegError),
    Bus(BusError),
}

/// What the daemon needs from any device backend.
/// `Send` = safe to move to another thread (checked by the compiler).
pub trait Transport: Send {
    fn read_reg(&mut self, addr: u8) -> Result<u8, TransportError>;
    fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), TransportError>;
    fn read_sample(&mut self) -> Result<Sample, TransportError>;
    fn describe(&self) -> String;
    /// Fault injection (simulation only).
    fn inject_fault(&mut self, fault: Fault);
    /// Return and clear the communication log.
    fn drain_log(&mut self) -> Vec<BusTxn>;
}

/// Simulated backend (software only, no electrical behaviour).
pub struct SimTransport {
    imu: VirtualImu,
    bus: SimBus,
}

impl SimTransport {
    pub fn new(profile: Profile, bus: BusKind) -> Self {
        SimTransport { imu: VirtualImu::new(profile), bus: SimBus::new(bus) }
    }
}

impl Transport for SimTransport {
    fn read_reg(&mut self, addr: u8) -> Result<u8, TransportError> {
        let sensor_value = self.imu.read_reg(addr).map_err(TransportError::Register)?;
        self.bus.read(addr, sensor_value).map_err(TransportError::Bus)
    }

    fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), TransportError> {
        let delivered = self.bus.write(addr, value).map_err(TransportError::Bus)?;
        if delivered {
            self.imu.write_reg(addr, value).map_err(TransportError::Register)?;
        }
        Ok(())
    }

    fn read_sample(&mut self) -> Result<Sample, TransportError> {
        self.imu.step();

        // Burst-read the 12 output bytes (accel XYZ, then gyro XYZ) through the bus
        let mut sensor_bytes = [0u8; 12];
        for (i, b) in sensor_bytes.iter_mut().enumerate() {
            *b = self
                .imu
                .read_reg(reg::OUT_ACC_X_L + i as u8)
                .map_err(TransportError::Register)?;
        }
        let bytes = self
            .bus
            .read_burst(reg::OUT_ACC_X_L, &sensor_bytes)
            .map_err(TransportError::Bus)?;

        // Raw codes -> engineering units, as firmware/host software would do
        let (afs, gfs) = (self.imu.accel_fs_g(), self.imu.gyro_fs_dps());
        let raw = |i: usize| i16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]);
        Ok(Sample {
            accel_g: [from_raw(raw(0), afs), from_raw(raw(1), afs), from_raw(raw(2), afs)],
            gyro_dps: [from_raw(raw(3), gfs), from_raw(raw(4), gfs), from_raw(raw(5), gfs)],
        })
    }

    fn describe(&self) -> String {
        format!(
            "simulated {} on {} (software only)",
            self.imu.profile.name(),
            self.bus.kind.name()
        )
    }

    fn inject_fault(&mut self, fault: Fault) {
        self.bus.fault = fault;
    }

    fn drain_log(&mut self) -> Vec<BusTxn> {
        self.bus.drain_log()
    }
}