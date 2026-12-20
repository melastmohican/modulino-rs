//! Modulino Thermo driver.
//!
//! Two hardware revisions share the Modulino Thermo product:
//!
//! - Boards before V0.5 use an **HS3003** at `0x44`. This driver wraps the
//!   [`hs3003`](https://crates.io/crates/hs3003) crate for it.
//! - Boards V0.5 and later use a **GXHT30C** (SHT3x protocol) at `0x45`, jumper selectable
//!   to `0x44`. It is handled by an internal SHT3x implementation.
//!
//! [`Thermo::new`] works out which one is fitted, so the same code runs on both boards. Use
//! [`Thermo::variant`] to see the result.
//!
//! # Detection
//!
//! Like `begin()` in the Arduino_Modulino library, `new` first probes `0x44` (an empty write
//! that must be ACKed), then `0x45`. At `0x44` the library assumes an HS3003. This driver
//! checks instead, because a V2 board jumpered to `0x44` would otherwise be misread: it sends
//! the SHT3x "read status" command (`0xF32D`) and treats the chip as an SHT3x only if the
//! reply is a valid 16-bit status word with a correct CRC-8 and all reserved status bits
//! zero. Any error or any other reply means HS3003.
//!
//! Unlike the Arduino library, no soft reset is sent to the SHT3x (this driver has no delay
//! provider at construction time).
//!
//! > [!WARNING]
//! > **EXPERIMENTAL**: the SHT3x (V2) path has NOT been tested on physical hardware, and the
//! > status probe sent to an HS3003 on a V1 board has not been bench-checked either.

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
    /// HS3003 (boards before V0.5), fixed address `0x44`.
    Hs3003,
    /// GXHT30C or another SHT3x-compatible chip (V0.5 and later), `0x45` or `0x44`.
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
/// Two board revisions exist: V1 (HS3003, `0x44`) and V2 (GXHT30C, an SHT3x, `0x45`, jumper
/// selectable to `0x44`). [`Thermo::new`] works out which one is fitted, so the same code runs
/// on both. Use [`Thermo::variant`] to see the result.
///
/// # Detection
///
/// Like `begin()` in the Arduino_Modulino library, `new` first probes `0x44` (an empty write
/// that must be ACKed), then `0x45`. At `0x44` the library assumes an HS3003. This driver
/// checks instead, because a V2 board jumpered to `0x44` would otherwise be misread: it sends
/// the SHT3x "read status" command (`0xF32D`) and treats the chip as an SHT3x only if the
/// reply is a 16-bit status word with a correct CRC-8 and all reserved status bits zero. Any
/// error or any other reply means HS3003. No soft reset is sent to the SHT3x (there is no
/// delay provider at construction time), unlike the Arduino library.
///
/// > [!WARNING]
/// > **EXPERIMENTAL**: the SHT3x (V2) path has NOT been tested on physical hardware, and the
/// > status probe sent to an HS3003 on a V1 board has not been bench-checked either.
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
    /// Probes `0x44`, then `0x45`. Returns [`Error::DeviceNotFound`] if neither ACKs.
    pub fn new(mut i2c: I2C) -> Result<Self, E> {
        if probe(&mut i2c, addresses::THERMO) {
            let variant = identify_at_primary(&mut i2c);
            return Ok(Self {
                i2c,
                address: addresses::THERMO,
                variant,
            });
        }
        if probe(&mut i2c, addresses::THERMO_V2) {
            return Ok(Self {
                i2c,
                address: addresses::THERMO_V2,
                variant: ThermoVariant::Sht3x,
            });
        }
        Err(Error::DeviceNotFound)
    }

    /// Create a new Thermo instance at an explicit address.
    ///
    /// Accepts `0x44` or `0x45` and returns [`Error::InvalidParameter`] for any other address.
    /// The chip is still identified by protocol at `0x44`; `0x45` is always an SHT3x. Returns
    /// [`Error::DeviceNotFound`] if the address does not ACK.
    pub fn new_with_address(mut i2c: I2C, address: u8) -> Result<Self, E> {
        let variant = match address {
            a if a == addresses::THERMO => {
                if !probe(&mut i2c, address) {
                    return Err(Error::DeviceNotFound);
                }
                identify_at_primary(&mut i2c)
            }
            a if a == addresses::THERMO_V2 => {
                if !probe(&mut i2c, address) {
                    return Err(Error::DeviceNotFound);
                }
                ThermoVariant::Sht3x
            }
            _ => return Err(Error::InvalidParameter),
        };
        Ok(Self {
            i2c,
            address,
            variant,
        })
    }

    /// Discover if a Thermo module is connected.
    ///
    /// Probes `0x44` (V1, or V2 jumpered) then `0x45` (V2) and returns the first address that
    /// ACKs.
    ///
    /// > [!WARNING]
    /// > **EXPERIMENTAL**: This feature is a work-in-progress and has NOT yet been tested on physical hardware.
    pub fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::THERMO, addresses::THERMO_V2];
        for &addr in &addresses {
            if i2c.write(addr, &[]).is_ok() {
                return Ok(addr);
            }
        }
        i2c.write(addresses[0], &[])
            .map(|_| addresses[0])
            .map_err(Error::I2c)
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

/// An empty write that ACKs means a device is present (Arduino: `endTransmission() == 0`).
fn probe<I2C: I2c>(i2c: &mut I2C, address: u8) -> bool {
    i2c.write(address, &[]).is_ok()
}

/// Decide which chip answers at `0x44` by sending the SHT3x status command.
///
/// SHT3x only if the reply is a status word with a valid CRC and zero reserved bits. Any
/// I2C error or other reply means HS3003. Never fails, so an HS3003 that rejects the command
/// is still used as before.
fn identify_at_primary<I2C: I2c>(i2c: &mut I2C) -> ThermoVariant {
    let address = addresses::THERMO;
    if i2c.write(address, &SHT3X_CMD_READ_STATUS).is_err() {
        return ThermoVariant::Hs3003;
    }
    let mut buf = [0u8; 3];
    if i2c.read(address, &mut buf).is_err() {
        return ThermoVariant::Hs3003;
    }
    let status = u16::from_be_bytes([buf[0], buf[1]]);
    if sht3x_crc8(&buf[0..2]) == buf[2] && status & SHT3X_STATUS_RESERVED_MASK == 0 {
        ThermoVariant::Sht3x
    } else {
        ThermoVariant::Hs3003
    }
}
