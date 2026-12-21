//! Modulino Thermo driver.
//!
//! Two hardware revisions share the Modulino Thermo product:
//!
//! - Boards before v0.5 use an **HS3003** at `0x44`. This driver wraps the
//!   [`hs3003`](https://crates.io/crates/hs3003) crate for it.
//! - Boards v0.5 and later use a **GXHT30C** (SHT3x protocol) at `0x45`, selectable with solder jumper SJ1
//!   to `0x44`. It is handled by an internal SHT3x implementation.
//!
//! [`Thermo::new`] works out which one is fitted, so the same code runs on both boards. Use
//! [`Thermo::variant`] to see the result.
//!
//! # Detection
//!
//! Like `begin()` in the Arduino_Modulino library, `new` looks at `0x44` first, then `0x45`.
//! At `0x44` the library assumes an HS3003. This driver checks instead, because a v0.5 board
//! with SJ1 set to `0x44` would otherwise be misread: it sends the SHT3x "read status" command
//! (`0xF32D`) and treats the chip as an SHT3x only if the reply is a valid 16-bit status word
//! with a correct CRC-8 and all reserved status bits zero. Otherwise a 1-byte read that gets
//! ACKed means HS3003. At `0x45` any reply to the status command means SHT3x.
//!
//! Presence is always tested with a **read**, never a zero-length write: `rp235x-hal` rejects
//! empty writes, and it reports `Ok` for a short write even when nothing ACKs it.
//!
//! Unlike the Arduino library, no soft reset is sent to the SHT3x (this driver has no delay
//! provider at construction time).
//!
//! Bench-tested on a Raspberry Pi Pico 2 (`rp235x-hal`) with a v0.3 board alone (`0x44`, HS3003),
//! a v0.5 board alone (`0x45`, SHT3x) and both chained (the v0.3 board is found first).

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
pub use hs3003::Error as Hs3003Error;
use hs3003::{Hs3003, Measurement};

use crate::{addresses, Error, Result};

/// Temperature and humidity measurement.
///
/// This is a re-export wrapper around the measurement from the `hs3003` crate.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct ThermoMeasurement {
    /// Temperature in degrees Celsius
    pub temperature: f32,
    /// Relative humidity in percentage (0-100)
    pub humidity: f32,
}

impl ThermoMeasurement {
    /// Create a new measurement.
    pub const fn new(temperature: f32, humidity: f32) -> Self {
        Self {
            temperature,
            humidity,
        }
    }

    /// Check if the measurement is valid.
    pub fn is_valid(&self) -> bool {
        self.temperature > -40.0
            && self.temperature < 125.0
            && self.humidity >= 0.0
            && self.humidity <= 100.0
    }
}

impl From<Measurement> for ThermoMeasurement {
    fn from(m: Measurement) -> Self {
        Self {
            temperature: m.temperature,
            humidity: m.humidity,
        }
    }
}

/// Which sensor is fitted on the Modulino Thermo board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ThermoVariant {
    /// HS3003 (boards before v0.5), fixed address `0x44`.
    Hs3003,
    /// GXHT30C or another SHT3x-compatible chip (v0.5 and later), `0x45` or `0x44`.
    Sht3x,
}

/// SHT3x single-shot measurement, high repeatability, no clock stretching (`SHT31_MEASUREMENT_SLOW`).
const SHT3X_CMD_MEASURE: [u8; 2] = [0x24, 0x00];
/// SHT3x "read status register" command.
const SHT3X_CMD_READ_STATUS: [u8; 2] = [0xF3, 0x2D];
/// Maximum measurement duration for high repeatability (SHT3x datasheet table 4; Arduino SHT31 waits 15 ms).
const SHT3X_MEASUREMENT_TIME_MS: u32 = 15;
/// Reserved bits of the SHT3x status word, which always read 0: bits 14, 12, 9:5 and 3:2.
const SHT3X_STATUS_RESERVED_MASK: u16 = 0x53EC;

/// CRC-8 used by the SHT3x family: polynomial `0x31`, initial value `0xFF`.
fn sht3x_crc8(data: &[u8]) -> u8 {
    let mut crc = 0xFFu8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x31
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Driver for the Modulino Thermo module (HS3003 or SHT3x sensor).
///
/// Two board generations exist: before v0.5 (HS3003, `0x44`) and v0.5 and later (GXHT30C, an SHT3x, `0x45`, solder jumper SJ1
/// selects `0x44`). [`Thermo::new`] works out which one is fitted, so the same code runs
/// on both. Use [`Thermo::variant`] to see the result.
///
/// # Detection
///
/// Like `begin()` in the Arduino_Modulino library, `new` looks at `0x44` first, then `0x45`.
/// At `0x44` the library assumes an HS3003. This driver checks instead, because a v0.5 board
/// with SJ1 set to `0x44` would otherwise be misread: it sends the SHT3x "read status" command
/// (`0xF32D`) and treats the chip as an SHT3x only if the reply is a 16-bit status word with a
/// correct CRC-8 and all reserved status bits zero. Otherwise a 1-byte read that gets ACKed
/// means HS3003. At `0x45` any reply to the status command means SHT3x. Presence is tested
/// with reads, not empty writes, which some HALs (`rp235x-hal`) reject or mis-report. No soft
/// reset is sent to the SHT3x (there is no delay provider at construction time), unlike the
/// Arduino library.
///
/// Bench-tested on a Raspberry Pi Pico 2 (`rp235x-hal`) with a v0.3 board alone, a v0.5 board alone
/// and both chained.
///
/// # Example
///
/// ```rust,ignore
/// use modulino::Thermo;
///
/// let mut thermo = Thermo::new(i2c)?;
///
/// // Read temperature and humidity (requires a delay provider)
/// let measurement = thermo.read(&mut delay)?;
/// println!("Temperature: {:.1}°C", measurement.temperature);
/// println!("Humidity: {:.1}%", measurement.humidity);
/// ```
pub struct Thermo<I2C> {
    i2c: I2C,
    address: u8,
    variant: ThermoVariant,
}

impl<I2C, E> Thermo<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new Thermo instance, detecting the board revision.
    ///
    /// Looks at `0x44`, then `0x45`. Returns [`Error::DeviceNotFound`] if nothing answers.
    pub fn new(mut i2c: I2C) -> Result<Self, E> {
        match detect(&mut i2c) {
            Some((address, variant)) => Ok(Self {
                i2c,
                address,
                variant,
            }),
            None => Err(Error::DeviceNotFound),
        }
    }

    /// Create a new Thermo instance at an explicit address.
    ///
    /// Accepts `0x44` or `0x45` and returns [`Error::InvalidParameter`] for any other address.
    /// The chip is still identified by protocol at `0x44`; `0x45` is always an SHT3x. Returns
    /// [`Error::DeviceNotFound`] if nothing answers at the address.
    pub fn new_with_address(mut i2c: I2C, address: u8) -> Result<Self, E> {
        let variant = match address {
            a if a == addresses::THERMO => detect_at_primary(&mut i2c),
            a if a == addresses::THERMO_V2 => {
                if is_sht3x(&mut i2c, address, false) {
                    Some(ThermoVariant::Sht3x)
                } else {
                    None
                }
            }
            _ => return Err(Error::InvalidParameter),
        };
        match variant {
            Some(variant) => Ok(Self {
                i2c,
                address,
                variant,
            }),
            None => Err(Error::DeviceNotFound),
        }
    }

    /// Discover if a Thermo module is connected.
    ///
    /// Returns the address (`0x44` or `0x45`) where a sensor answers, using the same detection
    /// as [`Thermo::new`].
    ///
    /// > [!WARNING]
    /// > **EXPERIMENTAL**: This feature is a work-in-progress and has NOT yet been tested on physical hardware.
    pub fn discover(i2c: &mut I2C) -> Result<u8, E> {
        detect(i2c)
            .map(|(address, _)| address)
            .ok_or(Error::DeviceNotFound)
    }

    /// Get the I2C address the sensor was found at (`0x44` or `0x45`).
    pub fn address(&self) -> u8 {
        self.address
    }

    /// Get the detected sensor variant.
    pub fn variant(&self) -> ThermoVariant {
        self.variant
    }

    /// Read temperature and humidity.
    ///
    /// This method triggers a measurement and waits for the result.
    /// It requires a delay provider that implements `DelayNs`.
    ///
    /// # Arguments
    ///
    /// * `delay` - A delay provider for waiting during measurement
    ///
    /// # Returns
    ///
    /// A `ThermoMeasurement` containing temperature (°C) and humidity (% RH). On an SHT3x,
    /// a reply that fails its CRC returns [`Error::DataError`].
    pub fn read<D: DelayNs>(&mut self, delay: &mut D) -> Result<ThermoMeasurement, E> {
        match self.variant {
            ThermoVariant::Hs3003 => {
                let mut sensor = Hs3003::new_with_address(&mut self.i2c, self.address);
                match sensor.read(delay) {
                    Ok(measurement) => Ok(measurement.into()),
                    Err(hs3003::Error::I2c(e)) => Err(Error::I2c(e)),
                }
            }
            ThermoVariant::Sht3x => self.read_sht3x(delay),
        }
    }

    /// Single-shot SHT3x measurement (command `0x2400`, 15 ms, 6 bytes with CRC per word).
    fn read_sht3x<D: DelayNs>(&mut self, delay: &mut D) -> Result<ThermoMeasurement, E> {
        self.i2c
            .write(self.address, &SHT3X_CMD_MEASURE)
            .map_err(Error::I2c)?;
        delay.delay_ms(SHT3X_MEASUREMENT_TIME_MS);

        let mut buf = [0u8; 6];
        self.i2c.read(self.address, &mut buf).map_err(Error::I2c)?;

        if sht3x_crc8(&buf[0..2]) != buf[2] || sht3x_crc8(&buf[3..5]) != buf[5] {
            return Err(Error::DataError);
        }

        let raw_temperature = u16::from_be_bytes([buf[0], buf[1]]);
        let raw_humidity = u16::from_be_bytes([buf[3], buf[4]]);
        Ok(ThermoMeasurement {
            // Same formulas as SHT31.h getTemperature() / getHumidity()
            temperature: raw_temperature as f32 * (175.0 / 65535.0) - 45.0,
            humidity: raw_humidity as f32 * (100.0 / 65535.0),
        })
    }

    /// Read temperature only.
    ///
    /// Convenience method that reads a full measurement and returns
    /// only the temperature value.
    pub fn temperature<D: DelayNs>(&mut self, delay: &mut D) -> Result<f32, E> {
        Ok(self.read(delay)?.temperature)
    }

    /// Read humidity only.
    ///
    /// Convenience method that reads a full measurement and returns
    /// only the humidity value.
    pub fn humidity<D: DelayNs>(&mut self, delay: &mut D) -> Result<f32, E> {
        Ok(self.read(delay)?.humidity)
    }

    /// Release the I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }
}

/// Find the sensor: `0x44` (HS3003, or an SHT3x jumpered there), then `0x45` (SHT3x).
fn detect<I2C: I2c>(i2c: &mut I2C) -> Option<(u8, ThermoVariant)> {
    if let Some(variant) = detect_at_primary(i2c) {
        return Some((addresses::THERMO, variant));
    }
    if is_sht3x(i2c, addresses::THERMO_V2, false) {
        return Some((addresses::THERMO_V2, ThermoVariant::Sht3x));
    }
    None
}

/// Decide what answers at `0x44`: an SHT3x if it returns a valid status word, otherwise an
/// HS3003 if a 1-byte read is ACKed, otherwise nothing.
fn detect_at_primary<I2C: I2c>(i2c: &mut I2C) -> Option<ThermoVariant> {
    if is_sht3x(i2c, addresses::THERMO, true) {
        return Some(ThermoVariant::Sht3x);
    }
    // An HS3003 ACKs a read at any time and returns its last measurement.
    let mut byte = [0u8; 1];
    if i2c.read(addresses::THERMO, &mut byte).is_ok() {
        return Some(ThermoVariant::Hs3003);
    }
    None
}

/// Send the SHT3x status command and read the reply in one write-then-read.
///
/// It must be a single transaction with a repeated start: an SHT3x NACKs reads for about 1 ms
/// after a command, and no delay provider is available here. A separate write followed by a
/// read fails on a real Modulino Thermo v0.5 (also with retries), while `write_read` works. It
/// also reports a missing device, which a separate short write does not on `rp235x-hal`.
///
/// With `strict` the reply must be a status word with a valid CRC and zero reserved bits (so
/// HS3003 data cannot pass by chance, about 1 time in 256 with the CRC alone); without it any
/// ACKed reply counts.
fn is_sht3x<I2C: I2c>(i2c: &mut I2C, address: u8, strict: bool) -> bool {
    let mut buf = [0u8; 3];
    if i2c
        .write_read(address, &SHT3X_CMD_READ_STATUS, &mut buf)
        .is_err()
    {
        return false;
    }
    if !strict {
        return true;
    }
    let status = u16::from_be_bytes([buf[0], buf[1]]);
    sht3x_crc8(&buf[0..2]) == buf[2] && status & SHT3X_STATUS_RESERVED_MASK == 0
}
