//! Modulino Distance driver.
//!
//! The Modulino Distance module uses a VL53L4CD Time-of-Flight sensor.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

// VL53L4CD Register Addresses
const VL53L4CD_SYSTEM_START: u16 = 0x0087;
const VL53L4CD_RESULT_RANGE_STATUS: u16 = 0x0089;
const VL53L4CD_RESULT_SPAD_NB: u16 = 0x008C;
const VL53L4CD_RESULT_FINAL_CROSSTALK_CORRECTED_RANGE_MM_SD0: u16 = 0x0096;
const VL53L4CD_SYSTEM_INTERRUPT_CLEAR: u16 = 0x0086;
const VL53L4CD_GPIO_HV_MUX_CTRL: u16 = 0x0030;
const VL53L4CD_GPIO_TIO_HV_STATUS: u16 = 0x0031;
const VL53L4CD_RANGE_CONFIG_A: u16 = 0x005E;
const VL53L4CD_RANGE_CONFIG_B: u16 = 0x0061;
const VL53L4CD_INTERMEASUREMENT_MS: u16 = 0x006C;
const VL53L4CD_FIRMWARE_SYSTEM_STATUS: u16 = 0x00E5;
const VL53L4CD_VHV_CONFIG_TIMEOUT_MACROP_LOOP_BOUND: u16 = 0x0008;
const VL53L4CD_IDENTIFICATION_MODEL_ID: u16 = 0x010F;

/// Model id of a VL53L4CD (and of a VL53L4ED), checked by `VL53L4CD::InitSensor`.
const VL53L4CD_MODEL_ID: u16 = 0xEBAA;

/// Polls of 1 ms before `SensorInit` gives up: the loop reads while `i < 1000`, so 1001 reads.
const POLLS_BEFORE_TIMEOUT: u16 = 1000;

// Default configuration of the ST VL53L4CD ULD driver (STM32duino VL53L4CD `vl53l4cd_api.cpp`),
// the table Arduino_Modulino loads. Registers `0x2D..=0x87`, one byte each. It sets the sigma
// threshold (`0x64..=0x65`) to 90 mm and the minimum count rate (`0x66..=0x67`) to 1.0 MCPS.
// The ST ultra-low-power driver uses a stricter table; do not mix the two.
const VL53L4CD_DEFAULT_CONFIGURATION: [u8; 91] = [
    0x12, 0x00, 0x00, 0x11, 0x02, 0x00, 0x02, 0x08, 0x00, 0x08, 0x10, 0x01, 0x01, 0x00, 0x00, 0x00,
    0x00, 0xFF, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x0B, 0x00, 0x00, 0x02, 0x14, 0x21,
    0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0xC8, 0x00, 0x00, 0x38, 0xFF, 0x01, 0x00, 0x08, 0x00,
    0x00, 0x01, 0xCC, 0x07, 0x01, 0xF1, 0x05, 0x00, 0xA0, 0x00, 0x80, 0x08, 0x38, 0x00, 0x00, 0x00,
    0x00, 0x0F, 0x89, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x07, 0x05, 0x06, 0x06, 0x00,
    0x00, 0x02, 0xC7, 0xFF, 0x9B, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
];

/// Raw `RESULT_RANGE_STATUS` value (low 5 bits) that the VL53L4CD API maps to status 0, "range valid".
///
/// `VL53L4CD_GetResult` translates the raw register through a 24-entry table (`status_rtn`);
/// only raw value 9 maps to 0. Every other raw value is an error or warning status.
const VL53L4CD_RANGE_VALID_RAW: u8 = 9;

/// Driver for the Modulino Distance module.
pub struct Distance<I2C> {
    device: I2cDevice<I2C>,
}

impl<I2C, E> Distance<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new Distance instance.
    pub fn new(i2c: I2C) -> Self {
        Self::new_with_address(i2c, addresses::DISTANCE)
    }

    /// Discover if a Distance module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::DISTANCE];
        for &addr in &addresses {
            if probe(i2c, addr).is_ok() {
                return Ok(addr);
            }
        }
        probe(i2c, addresses[0])
            .map(|_| addresses[0])
            .map_err(Error::I2c)
    }

    /// Create a new Distance instance with a custom address.
    pub fn new_with_address(i2c: I2C, address: u8) -> Self {
        Self {
            device: I2cDevice::new(i2c, address),
        }
    }

    /// Initialize the sensor.
    /// This performs the firmware loading and tuning required by the VL53L4CD.
    ///
    /// Follows `VL53L4CD::InitSensor` and `VL53L4CD_SensorInit` of the ST driver:
    ///
    /// - [`Error::DeviceNotFound`] if the model id (`0x010F`) is not `0xEBAA`. A VL53L4ED
    ///   reports the same id, so this does not tell the two chips apart.
    /// - [`Error::Timeout`] if the sensor does not boot, or does not report data ready after
    ///   the first measurement, within 1001 polls of 1 ms. After a data-ready timeout ranging
    ///   is stopped before the error is returned.
    pub fn init<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), E> {
        // 0. Check the chip id
        let id = self
            .device
            .read_reg16_u16(VL53L4CD_IDENTIFICATION_MODEL_ID)?;
        if id != VL53L4CD_MODEL_ID {
            return Err(Error::DeviceNotFound);
        }

        // 1. Wait for boot
        let mut attempts = 0;
        loop {
            let status = self.device.read_reg16_u8(VL53L4CD_FIRMWARE_SYSTEM_STATUS)?;
            if status == 0x03 {
                break;
            }
            attempts += 1;
            if attempts > POLLS_BEFORE_TIMEOUT {
                return Err(Error::Timeout);
            }
            delay.delay_ms(1);
        }

        // 2. Load default configuration
        for (i, &byte) in VL53L4CD_DEFAULT_CONFIGURATION.iter().enumerate() {
            self.device.write_reg16_u8(0x2D + i as u16, byte)?;
        }

        // 3. Start VHV
        self.device.write_reg16_u8(VL53L4CD_SYSTEM_START, 0x40)?;

        // 4. Wait for data ready
        attempts = 0;
        loop {
            if self.data_ready()? {
                break;
            }
            attempts += 1;
            if attempts > POLLS_BEFORE_TIMEOUT {
                // Do not leave the sensor ranging when init fails.
                let _ = self.stop_ranging();
                return Err(Error::Timeout);
            }
            delay.delay_ms(1);
        }

        self.clear_interrupt()?;
        self.stop_ranging()?;

        // 5. Apply specific settings
        self.device
            .write_reg16_u8(VL53L4CD_VHV_CONFIG_TIMEOUT_MACROP_LOOP_BOUND, 0x09)?;
        self.device.write_reg16_u8(0x000B, 0x00)?;
        self.device.write_reg16_u16(0x0024, 0x0500)?;

        // Set defaults
        self.set_timing_budget(20)?;
        // Use 50ms inter-measurement instead of 0 to ensure stability
        self.set_inter_measurement(50)?;

        Ok(())
    }

    /// Get the I2C address.
    pub fn address(&self) -> u8 {
        self.device.address
    }

    /// Set the timing budget in milliseconds.
    pub fn set_timing_budget(&mut self, budget_ms: u16) -> Result<(), E> {
        let (range_config_a, range_config_b) = match budget_ms {
            10 => (0x0001, 0x0001),
            15 => (0x0002, 0x0002),
            20 => (0x0005, 0x0005),
            33 => (0x000B, 0x000B),
            50 => (0x0013, 0x0013),
            100 => (0x0029, 0x0029),
            200 => (0x0055, 0x0055),
            500 => (0x00D6, 0x00D6),
            _ => (0x0005, 0x0005),
        };
        self.device
            .write_reg16_u16(VL53L4CD_RANGE_CONFIG_A, range_config_a)?;
        self.device
            .write_reg16_u16(VL53L4CD_RANGE_CONFIG_B, range_config_b)?;
        Ok(())
    }

    /// Set the inter-measurement period in milliseconds.
    pub fn set_inter_measurement(&mut self, period_ms: u32) -> Result<(), E> {
        // Simplified calculation for demo
        let osc_freq = 64000u32;
        if period_ms == 0 {
            self.device
                .write_reg16_u32(VL53L4CD_INTERMEASUREMENT_MS, 0)?;
        } else {
            let clock_pll = (period_ms as f32 * osc_freq as f32 / 1000.0) as u32;
            self.device
                .write_reg16_u32(VL53L4CD_INTERMEASUREMENT_MS, clock_pll)?;
        }
        Ok(())
    }

    /// Start continuous ranging.
    pub fn start_ranging(&mut self) -> Result<(), E> {
        self.device.write_reg16_u8(VL53L4CD_SYSTEM_START, 0x40)?;
        Ok(())
    }

    /// Stop ranging.
    pub fn stop_ranging(&mut self) -> Result<(), E> {
        self.device.write_reg16_u8(VL53L4CD_SYSTEM_START, 0x00)?;
        Ok(())
    }

    /// Check if new data is ready.
    pub fn data_ready(&mut self) -> Result<bool, E> {
        let polarity = (self.device.read_reg16_u8(VL53L4CD_GPIO_HV_MUX_CTRL)? & 0x10) >> 4;
        let status = self.device.read_reg16_u8(VL53L4CD_GPIO_TIO_HV_STATUS)? & 0x01;
        Ok(status != polarity)
    }

    /// Clear the interrupt flag.
    pub fn clear_interrupt(&mut self) -> Result<(), E> {
        self.device
            .write_reg16_u8(VL53L4CD_SYSTEM_INTERRUPT_CLEAR, 0x01)?;
        Ok(())
    }

    /// Read the distance measurement in millimetres.
    ///
    /// Returns `None` when the sensor reports an invalid range, as the Arduino_Modulino
    /// library does (it sets the distance to NaN). A reading is invalid when:
    ///
    /// - the raw range status is not 9, the only raw value the VL53L4CD API maps to
    ///   "range valid" (status 0), or
    /// - the number of SPADs used is 0 (the API then forces its status to 255).
    ///
    /// Use [`read_range_status`](Self::read_range_status) to see why a reading was rejected.
    /// The interrupt is cleared in every case.
    pub fn read_distance(&mut self) -> Result<Option<u16>, E> {
        let status = self.device.read_reg16_u8(VL53L4CD_RESULT_RANGE_STATUS)? & 0x1F;
        let spad_nb = self.device.read_reg16_u16(VL53L4CD_RESULT_SPAD_NB)?;
        let distance = self
            .device
            .read_reg16_u16(VL53L4CD_RESULT_FINAL_CROSSTALK_CORRECTED_RANGE_MM_SD0)?;
        self.clear_interrupt()?;

        if status != VL53L4CD_RANGE_VALID_RAW || spad_nb / 256 == 0 {
            return Ok(None);
        }
        Ok(Some(distance))
    }

    /// Read the raw range status (low 5 bits of `RESULT_RANGE_STATUS`) for debugging.
    ///
    /// This is the register value, not the mapped status from the ST API. A valid range
    /// reads as 9 here (status 0 after the API's translation table).
    pub fn read_range_status(&mut self) -> Result<u8, E> {
        let status = self.device.read_reg16_u8(VL53L4CD_RESULT_RANGE_STATUS)?;
        Ok(status & 0x1F)
    }

    /// Release the I2C bus.
    pub fn release(self) -> I2C {
        self.device.release()
    }
}
