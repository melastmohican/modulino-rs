//! Modulino Distance driver.
//!
//! The Modulino Distance module uses a VL53L4CD Time-of-Flight sensor.
//!
//! Only the VL53L4CD is supported. Arduino_Modulino also accepts a VL53L4ED (model id `0xECAA`,
//! tried when the VL53L4CD init fails); on a board with that chip [`Distance::init`] returns
//! [`Error::DeviceNotFound`](crate::Error::DeviceNotFound). VL53L4ED support waits for a Modulino with
//! that chip to test on.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::delay::DelayNs;
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::delay::DelayNs;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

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
const VL53L4CD_OSC_FREQ: u16 = 0x0006;
const VL53L4CD_RESULT_OSC_CALIBRATE_VAL: u16 = 0x00DE;

/// Model id of a VL53L4CD, checked by `VL53L4CD::InitSensor`. A VL53L4ED reports `0xECAA`
/// (`vl53l4ed_class.h`), which Arduino_Modulino tries as a fallback; this driver does not.
const VL53L4CD_MODEL_ID: u16 = 0xEBAA;

/// Pause before a write that follows a read, in microseconds.
///
/// On a Raspberry Pi Pico 2 (`rp235x-hal`, 100 kHz) a write that starts less than about 100 us
/// after a read is lost: the sensor is not ready and the HAL does not report it (bench, 22 Dec
/// 2026: after `write_read`, one or two writes of the interrupt clear never landed, three
/// back-to-back writes landed 39 times in 40, and one write after a pause of 300 us or more
/// landed 40 times in 40). Arduino's slower `Wire` leaves that gap by itself.
const WRITE_AFTER_READ_GAP_US: u32 = 300;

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

    /// Create a new Distance instance with a custom address.
    pub fn new_with_address(i2c: I2C, address: u8) -> Self {
        Self {
            device: I2cDevice::new(i2c, address),
        }
    }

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
impl<I2C, E> Distance<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Discover if a Distance module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::DISTANCE];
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

    /// Initialize the sensor.
    /// This performs the firmware loading and tuning required by the VL53L4CD.
    ///
    /// Follows `VL53L4CD::InitSensor` and `VL53L4CD_SensorInit` of the ST driver:
    ///
    /// - [`Error::DeviceNotFound`] if the model id (`0x010F`) is not `0xEBAA`. A VL53L4ED
    ///   reports `0xECAA`, so a board with that chip fails here (Arduino_Modulino falls back to
    ///   its VL53L4ED driver; this crate has none).
    /// - [`Error::Timeout`] if the sensor does not boot, or does not report data ready after
    ///   the first measurement, within 1001 polls of 1 ms. After a data-ready timeout ranging
    ///   is stopped before the error is returned.
    pub async fn init<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), E> {
        // 0. Check the chip id
        let id = self
            .device
            .read_reg16_u16(VL53L4CD_IDENTIFICATION_MODEL_ID)
            .await?;
        if id != VL53L4CD_MODEL_ID {
            return Err(Error::DeviceNotFound);
        }

        // 1. Wait for boot
        let mut attempts = 0;
        loop {
            let status = self
                .device
                .read_reg16_u8(VL53L4CD_FIRMWARE_SYSTEM_STATUS)
                .await?;
            if status == 0x03 {
                break;
            }
            attempts += 1;
            if attempts > POLLS_BEFORE_TIMEOUT {
                return Err(Error::Timeout);
            }
            delay.delay_ms(1).await;
        }

        // 2. Load default configuration. The first write follows the id and boot reads, so wait
        // first: register `0x2D` read back as 0 instead of ST's `0x12` after an immediate write
        // (see `WRITE_AFTER_READ_GAP_US`).
        delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
        for (i, &byte) in VL53L4CD_DEFAULT_CONFIGURATION.iter().enumerate() {
            self.device.write_reg16_u8(0x2D + i as u16, byte).await?;
        }

        // 3. Start VHV
        self.device
            .write_reg16_u8(VL53L4CD_SYSTEM_START, 0x40)
            .await?;

        // 4. Wait for data ready
        attempts = 0;
        loop {
            if self.data_ready().await? {
                break;
            }
            attempts += 1;
            if attempts > POLLS_BEFORE_TIMEOUT {
                // Do not leave the sensor ranging when init fails. The stop follows reads, so
                // wait first (see `WRITE_AFTER_READ_GAP_US`).
                delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
                let _ = self.stop_ranging().await;
                return Err(Error::Timeout);
            }
            delay.delay_ms(1).await;
        }

        self.clear_interrupt(delay).await?;
        self.stop_ranging().await?;

        // 5. Apply specific settings
        self.device
            .write_reg16_u8(VL53L4CD_VHV_CONFIG_TIMEOUT_MACROP_LOOP_BOUND, 0x09)
            .await?;
        self.device.write_reg16_u8(0x000B, 0x00).await?;
        self.device.write_reg16_u16(0x0024, 0x0500).await?;

        // Arduino_Modulino calls `setRangeTiming(20, 0)` (20 ms budget, continuous) after init.
        self.set_range_timing(20, 0, delay).await?;

        Ok(())
    }

    /// Set the timing budget and the inter-measurement period, both in milliseconds.
    ///
    /// Port of `VL53L4CD_SetRangeTiming` from the ST driver, so the register writes are the
    /// ones Arduino_Modulino makes. It reads the oscillator frequency (`0x0006`) and writes the
    /// inter-measurement period (`0x006C`) and the range configuration (`0x005E`, `0x0061`).
    ///
    /// - `timing_budget_ms` must be 10 to 200.
    /// - `inter_measurement_ms` of 0 is continuous mode. Otherwise it is autonomous low-power
    ///   mode and must be **longer** than the timing budget.
    ///
    /// Returns [`Error::InvalidParameter`] outside those limits or if the oscillator frequency
    /// reads 0. [`Distance::init`] sets 20 ms, continuous, as Arduino_Modulino does. Call
    /// [`start_ranging`](Self::start_ranging) after changing the timing while ranging is stopped.
    ///
    /// The first write follows reads, so it waits 300 us first; `delay` provides that pause.
    pub async fn set_range_timing<D: DelayNs>(
        &mut self,
        timing_budget_ms: u32,
        inter_measurement_ms: u32,
        delay: &mut D,
    ) -> Result<(), E> {
        let osc_frequency = self.device.read_reg16_u16(VL53L4CD_OSC_FREQ).await?;
        if osc_frequency == 0 || !(10..=200).contains(&timing_budget_ms) {
            return Err(Error::InvalidParameter);
        }
        // The ST code uses 32-bit unsigned arithmetic that may wrap; keep it that way.
        let macro_period_us = 2304u32.wrapping_mul(0x4000_0000 / osc_frequency as u32) >> 6;
        let mut timing_budget_us = timing_budget_ms * 1000;
        let inter_measurement: u32;

        if inter_measurement_ms == 0 {
            // Continuous mode
            inter_measurement = 0;
            timing_budget_us -= 2500;
        } else if inter_measurement_ms > timing_budget_ms {
            // Autonomous low-power mode
            let clock_pll = (self
                .device
                .read_reg16_u16(VL53L4CD_RESULT_OSC_CALIBRATE_VAL)
                .await?
                & 0x03FF) as f32;
            inter_measurement = (1.055f32 * inter_measurement_ms as f32 * clock_pll) as u32;
            timing_budget_us -= 4300;
            timing_budget_us /= 2;
        } else {
            return Err(Error::InvalidParameter);
        }

        // The reads above come first, so this write follows a read and waits (see
        // `WRITE_AFTER_READ_GAP_US`; bench: `0x006C` kept ST's table value after an immediate
        // write). The two range registers below follow a write and are not affected.
        delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
        self.device
            .write_reg16_u32(VL53L4CD_INTERMEASUREMENT_MS, inter_measurement)
            .await?;

        let timing_budget_us = timing_budget_us << 12;
        // `x` is 16 for range config A and 12 for B, as in the ST driver.
        let range_config = |x: u32| -> u16 {
            let tmp = macro_period_us.wrapping_mul(x);
            let mut ls_byte =
                (timing_budget_us.wrapping_add((tmp >> 6) >> 1) / (tmp >> 6)).wrapping_sub(1);
            let mut ms_byte: u16 = 0;
            while ls_byte & 0xFFFF_FF00 > 0 {
                ls_byte >>= 1;
                ms_byte += 1;
            }
            (ms_byte << 8) + (ls_byte & 0xFF) as u16
        };
        self.device
            .write_reg16_u16(VL53L4CD_RANGE_CONFIG_A, range_config(16))
            .await?;
        self.device
            .write_reg16_u16(VL53L4CD_RANGE_CONFIG_B, range_config(12))
            .await?;
        Ok(())
    }

    /// Start ranging.
    ///
    /// Port of `VL53L4CD_StartRanging`: writes `0x21` if the inter-measurement period
    /// (`0x006C`) is 0 (continuous mode, the default after [`init`](Self::init)) and `0x40`
    /// otherwise. Unlike the ST driver it does not wait for the first measurement: poll
    /// [`data_ready`](Self::data_ready). The start byte follows a read, so it waits 300 us first;
    /// `delay` provides that pause.
    pub async fn start_ranging<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), E> {
        let mut period = [0u8; 4];
        self.device
            .write_read(&VL53L4CD_INTERMEASUREMENT_MS.to_be_bytes(), &mut period)
            .await?;
        let start = if u32::from_be_bytes(period) == 0 {
            0x21
        } else {
            0x40
        };
        // The start byte follows the read of `0x006C`; after an immediate write the sensor stayed
        // idle (see `WRITE_AFTER_READ_GAP_US`).
        delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
        self.device
            .write_reg16_u8(VL53L4CD_SYSTEM_START, start)
            .await?;
        Ok(())
    }

    /// Stop ranging.
    ///
    /// If this follows a read, wait about 300 us first (see the note on `clear_interrupt`).
    pub async fn stop_ranging(&mut self) -> Result<(), E> {
        self.device
            .write_reg16_u8(VL53L4CD_SYSTEM_START, 0x00)
            .await?;
        Ok(())
    }

    /// Check if new data is ready.
    pub async fn data_ready(&mut self) -> Result<bool, E> {
        let polarity = (self.device.read_reg16_u8(VL53L4CD_GPIO_HV_MUX_CTRL).await? & 0x10) >> 4;
        let status = self
            .device
            .read_reg16_u8(VL53L4CD_GPIO_TIO_HV_STATUS)
            .await?
            & 0x01;
        Ok(status != polarity)
    }

    /// Clear the interrupt flag.
    ///
    /// It usually follows reads, so it waits 300 us first; `delay` provides that pause. Without
    /// it `data_ready` stayed true after `read_distance` in 200 of 200 tries on `rp235x-hal`
    /// (see `WRITE_AFTER_READ_GAP_US`).
    pub async fn clear_interrupt<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), E> {
        delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
        self.device
            .write_reg16_u8(VL53L4CD_SYSTEM_INTERRUPT_CLEAR, 0x01)
            .await?;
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
    /// The interrupt is cleared in every case, after a 300 us pause (see
    /// [`clear_interrupt`](Self::clear_interrupt)).
    pub async fn read_distance<D: DelayNs>(&mut self, delay: &mut D) -> Result<Option<u16>, E> {
        let status = self
            .device
            .read_reg16_u8(VL53L4CD_RESULT_RANGE_STATUS)
            .await?
            & 0x1F;
        let spad_nb = self.device.read_reg16_u16(VL53L4CD_RESULT_SPAD_NB).await?;
        let distance = self
            .device
            .read_reg16_u16(VL53L4CD_RESULT_FINAL_CROSSTALK_CORRECTED_RANGE_MM_SD0)
            .await?;
        self.clear_interrupt(delay).await?;

        if status != VL53L4CD_RANGE_VALID_RAW || spad_nb / 256 == 0 {
            return Ok(None);
        }
        Ok(Some(distance))
    }

    /// Read the raw range status (low 5 bits of `RESULT_RANGE_STATUS`) for debugging.
    ///
    /// This is the register value, not the mapped status from the ST API. A valid range
    /// reads as 9 here (status 0 after the API's translation table).
    pub async fn read_range_status(&mut self) -> Result<u8, E> {
        let status = self
            .device
            .read_reg16_u8(VL53L4CD_RESULT_RANGE_STATUS)
            .await?;
        Ok(status & 0x1F)
    }
}
