// imu.rs — SIMULATED 6-axis IMU (accelerometer + gyroscope).
// Register map and parameters are INVENTED / ILLUSTRATIVE for this project.
// They do NOT correspond to any real STMicroelectronics device.
#![allow(dead_code)] // remove once the daemon uses this module

/// Register addresses of the simulated IMU (invented).
pub mod reg {
    pub const WHO_AM_I: u8 = 0x00;    // read-only: device ID
    pub const CTRL_ACC: u8 = 0x01;    // [7:4] ODR code, [1:0] full-scale code
    pub const CTRL_GYR: u8 = 0x02;    // same layout as CTRL_ACC
    pub const STATUS: u8 = 0x03;      // read-only: bit0 accel ready, bit1 gyro ready
    pub const OUT_ACC_X_L: u8 = 0x10; // 0x10..0x15: accel X,Y,Z (i16, low byte first)
    pub const OUT_GYR_X_L: u8 = 0x16; // 0x16..0x1B: gyro X,Y,Z (i16, low byte first)
}

pub const REG_COUNT: usize = 0x20;

/// ODR code (CTRL bits 7:4) -> Hz. Code 0 = power-down. Codes 7..15 invalid.
const ODR_HZ: [f64; 7] = [0.0, 12.5, 26.0, 52.0, 104.0, 208.0, 416.0];
/// Full-scale code (CTRL bits 1:0) -> range.
const ACC_FS_G: [f64; 4] = [2.0, 4.0, 8.0, 16.0];
const GYR_FS_DPS: [f64; 4] = [250.0, 500.0, 1000.0, 2000.0];

/// Simulated device variants (generic names, not real products).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Profile {
    SimImuA,
    SimImuB,
}

/// Illustrative imperfections of a simulated variant (not datasheet values).
pub struct SimParams {
    pub accel_bias_g: [f64; 3],
    pub accel_noise_g: f64,
    pub gyro_bias_dps: [f64; 3],
    pub gyro_noise_dps: f64,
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

    pub fn who_am_i(&self) -> u8 {
        match self {
            Profile::SimImuA => 0xA1,
            Profile::SimImuB => 0xB2,
        }
    }

    pub fn params(&self) -> SimParams {
        match self {
            Profile::SimImuA => SimParams {
                accel_bias_g: [0.010, -0.005, 0.020],
                accel_noise_g: 0.002,
                gyro_bias_dps: [0.3, -0.2, 0.1],
                gyro_noise_dps: 0.05,
            },
            Profile::SimImuB => SimParams {
                accel_bias_g: [-0.030, 0.015, -0.040],
                accel_noise_g: 0.006,
                gyro_bias_dps: [1.0, -0.8, 0.5],
                gyro_noise_dps: 0.15,
            },
        }
    }

    fn seed(&self) -> u64 {
        match self {
            Profile::SimImuA => 0xA1A1_2026,
            Profile::SimImuB => 0xB2B2_2026,
        }
    }
}

/// Why a register access failed.
#[derive(Debug, PartialEq)]
pub enum RegError {
    InvalidAddress(u8),
    ReadOnly(u8),
}

/// One measurement in engineering units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub accel_g: [f64; 3],
    pub gyro_dps: [f64; 3],
}

/// The simulated IMU: profile + register file + noise generator.
pub struct VirtualImu {
    pub profile: Profile,
    regs: [u8; REG_COUNT],
    rng: Rng,
}

impl VirtualImu {
    pub fn new(profile: Profile) -> Self {
        let mut regs = [0u8; REG_COUNT];
        regs[reg::WHO_AM_I as usize] = profile.who_am_i();
        VirtualImu { profile, regs, rng: Rng::new(profile.seed()) }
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

    pub fn accel_odr_hz(&self) -> Option<f64> {
        ODR_HZ.get((self.regs[reg::CTRL_ACC as usize] >> 4) as usize).copied()
    }

    pub fn gyro_odr_hz(&self) -> Option<f64> {
        ODR_HZ.get((self.regs[reg::CTRL_GYR as usize] >> 4) as usize).copied()
    }

    pub fn accel_fs_g(&self) -> f64 {
        ACC_FS_G[(self.regs[reg::CTRL_ACC as usize] & 0x03) as usize]
    }

    pub fn gyro_fs_dps(&self) -> f64 {
        GYR_FS_DPS[(self.regs[reg::CTRL_GYR as usize] & 0x03) as usize]
    }

    /// Produce one new sample. Device assumed stationary and flat:
    /// gravity on +Z, no rotation.
    pub fn step(&mut self) {
        let p = self.profile.params();
        let true_accel_g = [0.0, 0.0, 1.0];
        let true_gyro_dps = [0.0, 0.0, 0.0];

        if self.accel_odr_hz().unwrap_or(0.0) > 0.0 {
            let fs = self.accel_fs_g();
            for axis in 0..3 {
                let value = true_accel_g[axis]
                    + p.accel_bias_g[axis]
                    + p.accel_noise_g * self.rng.gaussian();
                self.write_i16(reg::OUT_ACC_X_L + 2 * axis as u8, to_raw(value, fs));
            }
            self.regs[reg::STATUS as usize] |= 0b01;
        }

        if self.gyro_odr_hz().unwrap_or(0.0) > 0.0 {
            let fs = self.gyro_fs_dps();
            for axis in 0..3 {
                let value = true_gyro_dps[axis]
                    + p.gyro_bias_dps[axis]
                    + p.gyro_noise_dps * self.rng.gaussian();
                self.write_i16(reg::OUT_GYR_X_L + 2 * axis as u8, to_raw(value, fs));
            }
            self.regs[reg::STATUS as usize] |= 0b10;
        }
    }

    /// Read output registers and convert to engineering units.
    pub fn read_sample(&mut self) -> Sample {
        let (afs, gfs) = (self.accel_fs_g(), self.gyro_fs_dps());
        let mut s = Sample { accel_g: [0.0; 3], gyro_dps: [0.0; 3] };
        for axis in 0..3 {
            s.accel_g[axis] = from_raw(self.read_i16(reg::OUT_ACC_X_L + 2 * axis as u8), afs);
            s.gyro_dps[axis] = from_raw(self.read_i16(reg::OUT_GYR_X_L + 2 * axis as u8), gfs);
        }
        self.regs[reg::STATUS as usize] = 0;
        s
    }

    fn write_i16(&mut self, addr: u8, value: i16) {
        let [lo, hi] = value.to_le_bytes();
        self.regs[addr as usize] = lo;
        self.regs[addr as usize + 1] = hi;
    }

    fn read_i16(&self, addr: u8) -> i16 {
        i16::from_le_bytes([self.regs[addr as usize], self.regs[addr as usize + 1]])
    }
}

fn is_writable(addr: u8) -> bool {
    matches!(addr, reg::CTRL_ACC | reg::CTRL_GYR)
}

/// Engineering value -> 16-bit raw code. Values beyond full scale SATURATE.
pub fn to_raw(value: f64, full_scale: f64) -> i16 {
    let raw = (value / full_scale * 32768.0).round();
    raw.clamp(i16::MIN as f64, i16::MAX as f64) as i16
}

/// 16-bit raw code -> engineering value.
pub fn from_raw(raw: i16, full_scale: f64) -> f64 {
    raw as f64 * full_scale / 32768.0
}

/// Tiny deterministic random generator (xorshift64).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn gaussian(&mut self) -> f64 {
        let mut sum = 0.0;
        for _ in 0..12 {
            sum += self.uniform();
        }
        sum - 6.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled_imu() -> VirtualImu {
        let mut imu = VirtualImu::new(Profile::SimImuA);
        imu.write_reg(reg::CTRL_ACC, 0x40).unwrap();
        imu.write_reg(reg::CTRL_GYR, 0x40).unwrap();
        imu
    }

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
        assert_eq!(imu.write_reg(reg::WHO_AM_I, 0), Err(RegError::ReadOnly(reg::WHO_AM_I)));
        assert_eq!(imu.read_reg(reg::WHO_AM_I), Ok(0xA1));
    }

    #[test]
    fn invalid_address_fails() {
        let imu = VirtualImu::new(Profile::SimImuA);
        assert_eq!(imu.read_reg(0x7F), Err(RegError::InvalidAddress(0x7F)));
    }

    #[test]
    fn odr_and_full_scale_are_decoded() {
        let mut imu = VirtualImu::new(Profile::SimImuA);
        imu.write_reg(reg::CTRL_ACC, 0x41).unwrap();
        assert_eq!(imu.accel_odr_hz(), Some(104.0));
        assert_eq!(imu.accel_fs_g(), 4.0);
        imu.write_reg(reg::CTRL_ACC, 0xF0).unwrap();
        assert_eq!(imu.accel_odr_hz(), None);
    }

    #[test]
    fn powered_down_sensor_produces_no_data() {
        let mut imu = VirtualImu::new(Profile::SimImuA);
        imu.step();
        assert_eq!(imu.read_reg(reg::STATUS), Ok(0));
    }

    #[test]
    fn data_ready_is_set_then_cleared_by_read() {
        let mut imu = enabled_imu();
        imu.step();
        assert_eq!(imu.read_reg(reg::STATUS), Ok(0b11));
        imu.read_sample();
        assert_eq!(imu.read_reg(reg::STATUS), Ok(0));
    }

    #[test]
    fn stationary_sensor_sees_gravity_on_z_and_no_rotation() {
        let mut imu = enabled_imu();
        let n = 500;
        let mut sum_a = [0.0; 3];
        let mut sum_g = [0.0; 3];
        for _ in 0..n {
            imu.step();
            let s = imu.read_sample();
            for i in 0..3 {
                sum_a[i] += s.accel_g[i];
                sum_g[i] += s.gyro_dps[i];
            }
        }
        let mean = |sum: f64| sum / n as f64;
        assert!((mean(sum_a[2]) - 1.0).abs() < 0.05, "Z should be ~1 g");
        assert!(mean(sum_a[0]).abs() < 0.05, "X should be ~0 g");
        assert!(mean(sum_a[1]).abs() < 0.05, "Y should be ~0 g");
        for v in sum_g {
            assert!(mean(v).abs() < 1.0, "gyro should be ~0 dps");
        }
    }

    #[test]
    fn values_beyond_full_scale_saturate() {
        assert_eq!(to_raw(5.0, 2.0), i16::MAX);
        assert_eq!(to_raw(-5.0, 2.0), i16::MIN);
    }

    #[test]
    fn same_profile_gives_identical_samples() {
        let (mut a, mut b) = (enabled_imu(), enabled_imu());
        a.step();
        b.step();
        assert_eq!(a.read_sample(), b.read_sample());
    }
}