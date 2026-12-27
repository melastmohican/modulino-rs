//! Modulino Movement driver.
//!
//! The Modulino Movement module uses an LSM6DSOX IMU for accelerometer
//! and gyroscope measurements.
//!
//! Note: This driver provides a simplified interface. For full LSM6DSOX
//! functionality, consider using a dedicated LSM6DSOX driver crate.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

// LSM6DSOX register addresses
/// Attempts to write a configuration register before giving up.
const WRITE_ATTEMPTS: usize = 3;
const LSM6DSOX_CTRL1_XL: u8 = 0x10;
const LSM6DSOX_CTRL2_G: u8 = 0x11;
const LSM6DSOX_CTRL7_G: u8 = 0x16;
const LSM6DSOX_CTRL8_XL: u8 = 0x17;
const LSM6DSOX_STATUS_REG: u8 = 0x1E;
const LSM6DSOX_OUTX_L_G: u8 = 0x22;
const LSM6DSOX_OUTX_L_A: u8 = 0x28;
const LSM6DSOX_WHO_AM_I: u8 = 0x0F;

/// WHO_AM_I values accepted by Arduino_LSM6DSOX `begin()`.
const LSM6DSOX_WHO_AM_I_VALUES: [u8; 2] = [0x6C, 0x69];

// Configuration written by Arduino_LSM6DSOX `begin()` (LSM6DSOX.cpp:88-98).
/// CTRL2_G: gyroscope 104 Hz, 2000 dps.
const GYRO_CONFIG: u8 = 0x4C;
/// CTRL1_XL: accelerometer 104 Hz, +-4 g, ODR/4 low-pass filter.
const ACCEL_CONFIG: u8 = 0x4A;
/// CTRL7_G: gyroscope high-performance mode.
const CTRL7_G_CONFIG: u8 = 0x00;
/// CTRL8_XL: accelerometer ODR/4 low-pass filter.
const CTRL8_XL_CONFIG: u8 = 0x09;

/// Full-scale range of the accelerometer in g (`raw * 4 / 32768`).
const ACCEL_FULL_SCALE_G: f32 = 4.0;
/// Full-scale range of the gyroscope in dps (`raw * 2000 / 32768`).
const GYRO_FULL_SCALE_DPS: f32 = 2000.0;

/// 3-axis measurement values.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MovementValues {
    /// X-axis value
    pub x: f32,
    /// Y-axis value
    pub y: f32,
    /// Z-axis value
    pub z: f32,
}

impl MovementValues {
    /// Create new movement values.
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Calculate the magnitude of the vector.
    pub fn magnitude(&self) -> f32 {
        libm::sqrtf(self.x * self.x + self.y * self.y + self.z * self.z)
    }
}

impl From<(f32, f32, f32)> for MovementValues {
    fn from((x, y, z): (f32, f32, f32)) -> Self {
        Self::new(x, y, z)
    }
}

impl From<MovementValues> for (f32, f32, f32) {
    fn from(v: MovementValues) -> Self {
        (v.x, v.y, v.z)
    }
}

/// Driver for the Modulino Movement module (LSM6DSOX IMU).
///
/// # Example
///
/// ```rust,ignore
/// use modulino::Movement;
///
/// let mut movement = Movement::new(i2c)?;
///
/// // Read acceleration
/// let accel = movement.acceleration()?;
/// println!("Accel: x={:.2}g, y={:.2}g, z={:.2}g", accel.x, accel.y, accel.z);
///
/// // Read angular velocity
/// let gyro = movement.angular_velocity()?;
/// println!("Gyro: x={:.2}dps, y={:.2}dps, z={:.2}dps", gyro.x, gyro.y, gyro.z);
/// ```
pub struct Movement<I2C> {
    device: I2cDevice<I2C>,
}

impl<I2C, E> Movement<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Get the I2C address.
    pub fn address(&self) -> u8 {
        self.device.address
    }

    /// Release the I2C bus.
    pub fn release(self) -> I2C {
        self.device.release()
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<I2C, E> Movement<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new Movement instance with the default address (0x6A).
    pub async fn new(i2c: I2C) -> Result<Self, E> {
        Self::new_with_address(i2c, addresses::MOVEMENT[0]).await
    }

    /// Discover if a Movement module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = addresses::MOVEMENT;
        for &addr in &addresses {
            if probe(i2c, addr).await.is_ok() {
                return Ok(addr);
            }
        }
        probe(i2c, addresses[0])
            .await
            .map(|_| addresses[0])
            .map_err(Error::I2c)
    }

    /// Create a new Movement instance with a custom address.
    ///
    /// Valid addresses are 0x6A or 0x6B depending on the SA0 pin configuration.
    pub async fn new_with_address(i2c: I2C, address: u8) -> Result<Self, E> {
        let mut movement = Self {
            device: I2cDevice::new(i2c, address),
        };

        // Verify device identity
        let who_am_i = movement.device.read_reg(LSM6DSOX_WHO_AM_I).await?;
        if !LSM6DSOX_WHO_AM_I_VALUES.contains(&who_am_i) {
            return Err(Error::DeviceNotFound);
        }

        // Initialize with default settings
        movement.init().await?;

        Ok(movement)
    }

    /// Initialize the sensor with the same settings as the Arduino library.
    ///
    /// Gyroscope 104 Hz at 2000 dps, accelerometer 104 Hz at +-4 g. No software reset is
    /// issued, matching Arduino_LSM6DSOX `begin()`.
    ///
    /// Unlike the Arduino library, every register is written twice back to back, and then all
    /// four are read back; a register that did not take the value is written again. On
    /// `rp235x-hal` at 100 kHz a write that follows a read is silently dropped (bench, 26 Dec
    /// 2026: with the registers cleared first, a write-then-read-back loop landed all four
    /// registers in 0 of 30 runs, writing each twice landed them in 30 of 30), which left the
    /// gyroscope switched off (all zeros) or made `new` fail with [`Error::DataError`].
    async fn init(&mut self) -> Result<(), E> {
        let config = [
            (LSM6DSOX_CTRL2_G, GYRO_CONFIG),
            (LSM6DSOX_CTRL1_XL, ACCEL_CONFIG),
            (LSM6DSOX_CTRL7_G, CTRL7_G_CONFIG),
            (LSM6DSOX_CTRL8_XL, CTRL8_XL_CONFIG),
        ];
        for (reg, value) in config {
            self.write_twice(reg, value).await?;
        }
        for (reg, value) in config {
            self.verify(reg, value).await?;
        }
        Ok(())
    }

    /// Write a register twice back to back. The second write follows a write, not a read.
    async fn write_twice(&mut self, reg: u8, value: u8) -> Result<(), E> {
        self.device.write_reg(reg, value).await?;
        self.device.write_reg(reg, value).await?;
        Ok(())
    }

    /// Read a configuration register back; if it differs, write it again, up to
    /// `WRITE_ATTEMPTS` times.
    ///
    /// Returns [`Error::DataError`] if the register never reads back the written value.
    async fn verify(&mut self, reg: u8, value: u8) -> Result<(), E> {
        for _ in 0..WRITE_ATTEMPTS {
            if self.device.read_reg(reg).await? == value {
                return Ok(());
            }
            self.write_twice(reg, value).await?;
        }
        if self.device.read_reg(reg).await? == value {
            return Ok(());
        }
        Err(Error::DataError)
    }

    /// Read acceleration values.
    ///
    /// Returns acceleration in g (gravitational units), full scale +-4 g.
    pub async fn acceleration(&mut self) -> Result<MovementValues, E> {
        let mut buf = [0u8; 6];
        self.device.read_regs(LSM6DSOX_OUTX_L_A, &mut buf).await?;

        let x_raw = i16::from_le_bytes([buf[0], buf[1]]);
        let y_raw = i16::from_le_bytes([buf[2], buf[3]]);
        let z_raw = i16::from_le_bytes([buf[4], buf[5]]);

        // Convert to g, as `raw * 4 / 32768`
        Ok(MovementValues {
            x: x_raw as f32 * ACCEL_FULL_SCALE_G / 32768.0,
            y: y_raw as f32 * ACCEL_FULL_SCALE_G / 32768.0,
            z: z_raw as f32 * ACCEL_FULL_SCALE_G / 32768.0,
        })
    }

    /// Get the magnitude of acceleration.
    ///
    /// When at rest on Earth, this should be approximately 1.0g due to gravity.
    pub async fn acceleration_magnitude(&mut self) -> Result<f32, E> {
        Ok(self.acceleration().await?.magnitude())
    }

    /// Read angular velocity (gyroscope) values.
    ///
    /// Returns angular velocity in degrees per second (dps), full scale +-2000 dps.
    pub async fn angular_velocity(&mut self) -> Result<MovementValues, E> {
        let mut buf = [0u8; 6];
        self.device.read_regs(LSM6DSOX_OUTX_L_G, &mut buf).await?;

        let x_raw = i16::from_le_bytes([buf[0], buf[1]]);
        let y_raw = i16::from_le_bytes([buf[2], buf[3]]);
        let z_raw = i16::from_le_bytes([buf[4], buf[5]]);

        // Convert to dps, as `raw * 2000 / 32768`
        Ok(MovementValues {
            x: x_raw as f32 * GYRO_FULL_SCALE_DPS / 32768.0,
            y: y_raw as f32 * GYRO_FULL_SCALE_DPS / 32768.0,
            z: z_raw as f32 * GYRO_FULL_SCALE_DPS / 32768.0,
        })
    }

    /// Alias for `angular_velocity()`.
    pub async fn gyro(&mut self) -> Result<MovementValues, E> {
        self.angular_velocity().await
    }

    /// Check if new acceleration and gyroscope data are both available.
    ///
    /// Matches `available()` in the Arduino_Modulino library, which requires
    /// `accelerationAvailable() && gyroscopeAvailable()`. If only one of the two has a fresh
    /// sample, this returns `false`.
    pub async fn data_ready(&mut self) -> Result<bool, E> {
        let status = self.device.read_reg(LSM6DSOX_STATUS_REG).await?;
        // XLDA (bit 0) and GDA (bit 1) must both be set
        Ok((status & 0x03) == 0x03)
    }
}
