// imu.rs — SIMULATED 6-axis IMU (accelerometer + gyroscope).
// The register map below is INVENTED for this project.
// It does NOT correspond to any real STMicroelectronics device.
#![allow(dead_code)] // remove once the daemon uses this module (step 3)

/// Register addresses of the simulated IMU (invented).
pub mod reg {
    pub const WHO_AM_I: u8 = 0x00;    // read-only: device ID
    pub const CTRL_ACC: u8 = 0x01;    // [7:4] ODR code, [1:0] full-scale code
    pub const CTRL_GYR: u8 = 0x02;    // same layout as CTRL_ACC
    pub const STATUS: u8 = 0x03;      // read-only: bit0 accel ready, bit1 gyro ready
    pub const OUT_ACC_X_L: u8 = 0x10; // 0x10..0x15: accel X,Y,Z (i16, low byte first)
    pub const OUT_GYR_X_L: u8 = 0x16; // 0x16..0x1B: gyro X,Y,Z (i16, low byte first)
}

/// Number of registers in the simulated register file.
pub const REG_COUNT: usize = 0x20;

/// Simulated device variants (generic names, not real products).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    SimImuA,
    SimImuB,
}

impl Profile {
    pub fn from_name(name: &str) -> Option<Profile> {
        match name {
            "SIM-IMU-A" => Some(Profile::SimImuA),
            "SIM-IMU-B" => Some(Profile::SimImuB),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Profile::SimImuA => "SIM-IMU-A",
            Profile::SimImuB => "SIM-IMU-B",
        }
    }

    /// Value of the WHO_AM_I register for each variant (invented).
    pub fn who_am_i(&self) -> u8 {
        match self {
            Profile::SimImuA => 0xA1,
            Profile::SimImuB => 0xB2,
        }
    }
}

/// Why a register access failed.
#[derive(Debug, PartialEq)]
pub enum RegError {
    InvalidAddress(u8),
    ReadOnly(u8),
}

/// The simulated IMU: a profile plus its register file.
pub struct VirtualImu {
    pub profile: Profile,
    regs: [u8; REG_COUNT],
}

impl VirtualImu {
    pub fn new(profile: Profile) -> Self {
        let mut regs = [0u8; REG_COUNT];
        regs[reg::WHO_AM_I as usize] = profile.who_am_i();
        VirtualImu { profile, regs }
    }

    pub fn read_reg(&self, addr: u8) -> Result<u8, RegError> {
        self.regs
            .get(addr as usize)
            .copied()
            .ok_or(RegError::InvalidAddress(addr))
    }

    pub fn write_reg(&mut self, addr: u8, value: u8) -> Result<(), RegError> {
        if addr as usize >= REG_COUNT {
            return Err(RegError::InvalidAddress(addr));
        }
        if !is_writable(addr) {
            return Err(RegError::ReadOnly(addr));
        }
        self.regs[addr as usize] = value;
        Ok(())
    }
}

/// Only the control registers can be written.
fn is_writable(addr: u8) -> bool {
    matches!(addr, reg::CTRL_ACC | reg::CTRL_GYR)
}

// ---------- Unit tests ----------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_am_i_depends_on_profile() {
        assert_eq!(VirtualImu::new(Profile::SimImuA).read_reg(reg::WHO_AM_I), Ok(0xA1));
        assert_eq!(VirtualImu::new(Profile::SimImuB).read_reg(reg::WHO_AM_I), Ok(0xB2));
    }

    #[test]
    fn control_register_write_then_read() {
        let mut imu = VirtualImu::new(Profile::SimImuA);
        imu.write_reg(reg::CTRL_ACC, 0x41).unwrap();
        assert_eq!(imu.read_reg(reg::CTRL_ACC), Ok(0x41));
    }

    #[test]
    fn writing_read_only_register_fails() {
        let mut imu = VirtualImu::new(Profile::SimImuA);
        assert_eq!(imu.write_reg(reg::WHO_AM_I, 0x00), Err(RegError::ReadOnly(reg::WHO_AM_I)));
        assert_eq!(imu.read_reg(reg::WHO_AM_I), Ok(0xA1)); // unchanged
    }

    #[test]
    fn invalid_address_fails() {
        let imu = VirtualImu::new(Profile::SimImuA);
        assert_eq!(imu.read_reg(0x7F), Err(RegError::InvalidAddress(0x7F)));
    }
}