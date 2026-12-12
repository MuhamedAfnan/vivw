# MEMS IMU Fundamentals

An **IMU** (Inertial Measurement Unit) combines a 3-axis **accelerometer** and a 3-axis
**gyroscope** (6 axes); some add a magnetometer (9 axes). **MEMS** = Micro-Electro-Mechanical
Systems: tiny mechanical structures etched in silicon, read electrically.

## Accelerometer

- A **proof mass** on springs moves when the package accelerates.
- Movement changes the **capacitance** between the mass and fixed electrodes; an ASIC
  converts it to a digital value.
- It measures **specific force**, so at rest it reads **gravity**: lying flat → ≈ +1 g on Z,
  ≈ 0 g on X and Y. That is why VIVW's plausibility test expects Z ≈ 1 g.
- Unit: g (1 g ≈ 9.81 m/s²) or m/s².

## Gyroscope

- A mass is kept **vibrating**. When the package rotates, the **Coriolis effect** creates a
  small force perpendicular to the vibration, proportional to the angular rate.
- Measures **angular rate**, not angle. At rest it reads ≈ 0 °/s plus a **zero-rate offset**.
- Unit: degrees per second (°/s, dps).

## Key parameters (what a datasheet specifies and a validation bench checks)

| Parameter | Meaning | VIVW model |
|---|---|---|
| **Full scale (FS)** | Measurement range, e.g. ±2/4/8/16 g | Yes (CTRL bits 1:0) |
| **Sensitivity** | Value of one LSB (mg/LSB, mdps/LSB). Depends on FS | Yes (raw × FS / 32768) |
| **ODR** | Output data rate (Hz) | Stored in register, not time-enforced |
| **Zero-g offset / zero-rate level** | Output when there is no input = **bias** | Yes, per profile |
| **Noise density** | Noise per √Hz; total noise grows with bandwidth | Simplified Gaussian noise |
| **Saturation** | Input beyond FS clips at ±32767 | Yes |
| **Cross-axis sensitivity** | Input on one axis leaking into another | No |
| **Temperature drift** | Offset/sensitivity change with temperature | No |
| **Self-test** | Internal actuation to check the mechanics | No |
| **Data-ready / interrupts** | Pins or flags signalling new data or events | STATUS flags |
| **FIFO** | Internal buffer so the host reads in bursts | No (test reported as SKIP) |
| **Interfaces** | SPI, I²C, often I3C | SPI, I²C simulated |

## Raw data to engineering units

```
value = raw_int16 × full_scale / 32768
```
At ±2 g, 1 g ≈ raw 16384. The 16-bit output is usually two registers (low byte, high byte).

## Typical bring-up sequence of a real IMU (generic)

1. Power up, wait for boot time from the datasheet.
2. Read **WHO_AM_I** and compare with the expected ID.
3. Optional software reset.
4. Configure ODR, full scale, filters, interrupts, FIFO.
5. Poll the data-ready flag or wait for the data-ready interrupt.
6. Burst-read the output registers, convert to units.

## Using a real datasheet

For real numbers, use the datasheet of a specific device, for example one of ST's 6-axis
IMUs such as the LSM6DSO family, and its application notes. Keep those values separate from
this project: **SIM-IMU-A/B are invented profiles** with illustrative bias and noise values,
not ST specifications.
