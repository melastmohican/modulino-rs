//! Modulino Light sensor driver.
//!
//! The Modulino Light module uses an LTR-381RGB sensor for
//! measuring RGB color, infrared, and ambient light levels.
//!
//! The Modulino Light module uses an LTR-381RGB sensor for
//! measuring RGB color, infrared, and ambient light levels.
//!
//! Note: This is an internal implementation because no stable `no_std` Rust crate
//! currently exists for the LTR-381RGB sensor.

use crate::i2c_device::probe;
use crate::{Error, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::delay::DelayNs;
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::delay::DelayNs;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Measurement result from the Light sensor.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
///
/// The red, green, blue and infrared values are raw ADC counts, not the 0 to 255 values that
/// Arduino's `getColor()` returns. At the default 16-bit resolution they range from 0 to 65534;
/// at 20 bit they go up to 1048575. To get Arduino's 0 to 255, compute
/// `count * 255 / res.max_value()` (see [`Resolution::max_value`]).
pub struct LightMeasurement {
    /// Red channel, raw ADC counts.
    pub red: u32,
    /// Green channel, raw ADC counts.
    pub green: u32,
    /// Blue channel, raw ADC counts.
    pub blue: u32,
    /// Infrared channel, raw ADC counts.
    pub ir: u32,
    /// Raw ambient light (Green channel)
    pub raw_lux: u32,
    /// Calculated ambient light in Lux
    pub lux: f32,
}

impl LightMeasurement {
    /// Get the approximate color name for this measurement.
    ///
    /// The channels are normalised by 65534, the 16-bit maximum that `init` configures (and that
    /// Arduino_LTR381RGB uses at its default). After
    /// [`Light::set_config`] with a higher resolution the counts are larger, every channel
    /// clamps toward 1.0 and the name drifts to white. Use 16-bit resolution for color names.
    pub fn color_name(&self) -> ColorName {
        ColorName::from_rgb(self.red, self.green, self.blue)
    }
}

/// A human-readable color description.
///
/// Implements `Display` to provide strings like "VERY PALE DARK BLUE".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorName {
    base: &'static str,
    lightness: Option<&'static str>,
    saturation: Option<&'static str>,
}

impl ColorName {
    fn from_rgb(r: u32, g: u32, b: u32) -> Self {
        let (h, s, l) = rgb_to_hsl(r, g, b);

        // Special cases
        if l > 90.0 {
            return Self::new("WHITE", None, None);
        }
        if l <= 0.20 {
            return Self::new("BLACK", None, None);
        }
        if s < 10.0 {
            return if l < 50.0 {
                Self::new("DARK GRAY", None, None)
            } else {
                Self::new("LIGHT GRAY", None, None)
            };
        }

        let base = match h {
            h if !(15.0..345.0).contains(&h) => "RED",
            h if h < 45.0 => "ORANGE",
            h if h < 75.0 => "YELLOW",
            h if h < 105.0 => "LIME",
            h if h < 135.0 => "GREEN",
            h if h < 165.0 => "SPRING GREEN",
            h if h < 195.0 => "CYAN",
            h if h < 225.0 => "AZURE",
            h if h < 255.0 => "BLUE",
            h if h < 285.0 => "VIOLET",
            h if h < 315.0 => "MAGENTA",
            _ => "ROSE",
        };

        let lightness = match l {
            l if l < 20.0 => Some("VERY DARK"),
            l if l < 40.0 => Some("DARK"),
            l if l > 80.0 => Some("VERY LIGHT"),
            l if l > 60.0 => Some("LIGHT"),
            _ => None,
        };

        let saturation = match s {
            s if s < 20.0 => Some("VERY PALE"),
            s if s < 40.0 => Some("PALE"),
            s if s > 80.0 => Some("VERY VIVID"),
            s if s > 60.0 => Some("VIVID"),
            _ => None,
        };

        Self::new(base, lightness, saturation)
    }

    const fn new(
        base: &'static str,
        lightness: Option<&'static str>,
        saturation: Option<&'static str>,
    ) -> Self {
        Self {
            base,
            lightness,
            saturation,
        }
    }
}

impl core::fmt::Display for ColorName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if let Some(s) = self.saturation {
            write!(f, "{} ", s)?;
        }
        if let Some(l) = self.lightness {
            write!(f, "{} ", l)?;
        }
        write!(f, "{}", self.base)
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for ColorName {
    fn format(&self, f: defmt::Formatter) {
        if let Some(s) = self.saturation {
            defmt::write!(f, "{} ", s);
        }
        if let Some(l) = self.lightness {
            defmt::write!(f, "{} ", l);
        }
        defmt::write!(f, "{}", self.base);
    }
}

/// Available gain settings for the LTR-381RGB sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Gain {
    /// 1x Gain
    Gain1x = 0x00,
    /// 3x Gain
    Gain3x = 0x01,
    /// 6x Gain
    Gain6x = 0x02,
    /// 9x Gain
    Gain9x = 0x03,
    /// 18x Gain
    Gain18x = 0x04,
}

impl Gain {
    /// Get the numeric gain factor.
    pub fn factor(&self) -> f32 {
        match self {
            Gain::Gain1x => 1.0,
            Gain::Gain3x => 3.0,
            Gain::Gain6x => 6.0,
            Gain::Gain9x => 9.0,
            Gain::Gain18x => 18.0,
        }
    }
}

/// Available ADC resolutions for the LTR-381RGB sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Resolution {
    /// 20-bit resolution (400ms integration time)
    Res20Bit = 0x00,
    /// 19-bit resolution (200ms integration time)
    Res19Bit = 0x01,
    /// 18-bit resolution (100ms integration time)
    Res18Bit = 0x02,
    /// 17-bit resolution (50ms integration time)
    Res17Bit = 0x03,
    /// 16-bit resolution (25ms integration time)
    Res16Bit = 0x04,
}

impl Resolution {
    /// Get the timing factor (Integration Time / 100ms).
    pub fn factor(&self) -> f32 {
        match self {
            Resolution::Res20Bit => 4.0,  // 400ms
            Resolution::Res19Bit => 2.0,  // 200ms
            Resolution::Res18Bit => 1.0,  // 100ms
            Resolution::Res17Bit => 0.5,  // 50ms
            Resolution::Res16Bit => 0.25, // 25ms
        }
    }

    /// Get the maximum ADC value for this resolution.
    pub fn max_value(&self) -> u32 {
        match self {
            Resolution::Res20Bit => 1048575,
            Resolution::Res19Bit => 524287,
            Resolution::Res18Bit => 262143,
            Resolution::Res17Bit => 131071,
            Resolution::Res16Bit => 65534, // As used in Arduino library
        }
    }
}

/// Available measurement rates for the LTR-381RGB sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MeasurementRate {
    /// 25ms
    Rate25ms = 0x00,
    /// 50ms
    Rate50ms = 0x01,
    /// 100ms
    Rate100ms = 0x02,
    /// 200ms
    Rate200ms = 0x03,
    /// 400ms
    Rate400ms = 0x04,
    /// 500ms
    Rate500ms = 0x05,
    /// 1000ms
    Rate1000ms = 0x06,
    /// 2000ms
    Rate2000ms = 0x07,
}

/// Pause before a write that follows a read, in microseconds (see `Light::init`; same value and
/// reason as in `distance.rs`).
const WRITE_AFTER_READ_GAP_US: u32 = 300;

/// Status polls before a measurement gives up. One poll takes about 0.4 ms at 100 kHz, so this
/// covers the longest conversion (20 bit, 400 ms) with a margin at 100 kHz and 400 kHz.
const POLLS_BEFORE_TIMEOUT: u32 = 5000;

/// `MAIN_STATUS` bit 3: new data in the ALS/colour registers.
const STATUS_DATA_READY: u8 = 0x08;

/// `MAIN_STATUS` bit 5: power-on event, the sensor was reset (a brown-out, for example) and its
/// registers are back at their defaults. Reading the status register clears it.
const STATUS_POWER_ON: u8 = 0x20;

/// Driver for the Modulino Light module (LTR-381RGB sensor).
pub struct Light<I2C> {
    i2c: I2C,
    address: u8,
    current_gain: Gain,
    current_res: Resolution,
}

impl<I2C, E> Light<I2C>
where
    I2C: I2c<Error = E>,
{
    const REG_MAIN_CTRL: u8 = 0x00;
    const REG_MEAS_RATE: u8 = 0x04;
    const REG_GAIN: u8 = 0x05;
    const REG_PART_ID: u8 = 0x06;
    const REG_MAIN_STATUS: u8 = 0x07;
    const REG_DATA_IR: u8 = 0x0A;
    const REG_DATA_GREEN: u8 = 0x0D;

    /// Create a new Light instance.
    pub fn new(i2c: I2C) -> Self {
        Self::new_with_address(i2c, addresses::LIGHT)
    }

    /// Create a new Light instance with a custom address.
    pub fn new_with_address(i2c: I2C, address: u8) -> Self {
        Self {
            i2c,
            address,
            current_gain: Gain::Gain18x,
            current_res: Resolution::Res16Bit,
        }
    }

    /// Release the I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<I2C, E> Light<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Discover if a Light module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::LIGHT];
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
    ///
    /// The gain write follows a read, so it waits 300 us first; `delay` provides that pause.
    pub async fn init<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), E> {
        // Verify Part ID
        let mut part_id = [0u8; 1];
        self.i2c
            .write_read(self.address, &[Self::REG_PART_ID], &mut part_id)
            .await
            .map_err(Error::I2c)?;
        if (part_id[0] & 0xF0) != 0xC0 {
            return Err(Error::DeviceNotFound);
        }

        // Clear status
        let mut status = [0u8; 1];
        self.i2c
            .write_read(self.address, &[Self::REG_MAIN_STATUS], &mut status)
            .await
            .map_err(Error::I2c)?;

        // Default config: 18x gain, 16-bit res, 25ms rate (Standard Arduino Modulino).
        // The gain write directly follows the status read. On the rp235x-hal at 100 kHz a write
        // that starts less than about 100 us after a read is lost without an error (bench 24 Dec
        // 2026: gain and rate read back as the chip defaults `0x01` and `0x22`), so wait first.
        // The writes after it follow writes.
        delay.delay_us(WRITE_AFTER_READ_GAP_US).await;
        self.set_gain(Gain::Gain18x).await?;
        self.set_config(Resolution::Res16Bit, MeasurementRate::Rate25ms)
            .await?;

        // Enable RGB mode
        self.enable(true).await?;

        Ok(())
    }

    /// Enable or disable the sensor measurements.
    pub async fn enable(&mut self, enabled: bool) -> Result<(), E> {
        // `MAIN_CTRL` bit 1 enables measuring, bit 2 selects colour-sensor (RGB) mode instead of
        // ALS-only mode (Arduino_LTR381RGB: `enableRGB` writes 0x06, `enableALS` 0x02).
        // Bench (Dec 2026): IR is valid in RGB mode too, so one mode serves all four channels.
        let val = if enabled { 0x06 } else { 0x00 };
        self.i2c
            .write(self.address, &[Self::REG_MAIN_CTRL, val])
            .await
            .map_err(Error::I2c)
    }

    /// Set sensor gain.
    pub async fn set_gain(&mut self, gain: Gain) -> Result<(), E> {
        self.i2c
            .write(self.address, &[Self::REG_GAIN, gain as u8])
            .await
            .map_err(Error::I2c)?;
        self.current_gain = gain;
        Ok(())
    }

    /// Set ADC resolution and measurement rate.
    pub async fn set_config(&mut self, res: Resolution, rate: MeasurementRate) -> Result<(), E> {
        let val = ((res as u8) << 4) | (rate as u8);
        self.i2c
            .write(self.address, &[Self::REG_MEAS_RATE, val])
            .await
            .map_err(Error::I2c)?;
        self.current_res = res;
        Ok(())
    }

    /// Read the infrared channel value.
    pub async fn ir(&mut self) -> Result<u32, E> {
        self.read_channel(Self::REG_DATA_IR).await
    }

    /// Read the raw ambient light level (Green channel).
    pub async fn raw_lux(&mut self) -> Result<u32, E> {
        self.read_channel(Self::REG_DATA_GREEN).await
    }

    /// Read the calculated ambient light level in Lux.
    ///
    /// Matches Arduino_LTR381RGB: the IR correction uses an integer ratio
    /// `ir / green`, so it only applies when IR is at least the green count.
    /// Unlike Arduino the result is not truncated to an integer. It waits for new data like
    /// [`Light::read`], so IR and green come from the same conversion.
    pub async fn lux(&mut self) -> Result<f32, E> {
        Ok(self.read().await?.lux)
    }

    /// Read all sensor values including calculated Lux.
    ///
    /// Returns [`Error::DeviceReset`] when `MAIN_STATUS` bit 5 reports a power-on event (the
    /// sensor lost its configuration; call [`Light::init`] again). Otherwise waits until bit 3
    /// reports new data (at most 5000 polls, then [`Error::Timeout`]), then reads IR, green, red and blue (`0x0A..0x15`) in one
    /// 12-byte transaction, so all four come from the same conversion. Arduino_Modulino reads
    /// the same way (it also waits for bit 3). `init` leaves the sensor in RGB mode, where the
    /// IR channel is valid too (checked on the bench against the Arduino library).
    pub async fn read(&mut self) -> Result<LightMeasurement, E> {
        let mut polls = 0;
        loop {
            let mut status = [0u8; 1];
            self.i2c
                .write_read(self.address, &[Self::REG_MAIN_STATUS], &mut status)
                .await
                .map_err(Error::I2c)?;
            if status[0] & STATUS_POWER_ON != 0 {
                // Arduino_LTR381RGB `available()` resets and runs `begin()` here. The registers
                // are back at their defaults (gain, rate and `MAIN_CTRL`), so tell the caller.
                return Err(Error::DeviceReset);
            }
            if status[0] & STATUS_DATA_READY != 0 {
                break;
            }
            polls += 1;
            if polls >= POLLS_BEFORE_TIMEOUT {
                return Err(Error::Timeout);
            }
        }

        let mut buf = [0u8; 12];
        self.i2c
            .write_read(self.address, &[Self::REG_DATA_IR], &mut buf)
            .await
            .map_err(Error::I2c)?;
        let channel = |i: usize| -> u32 {
            (buf[i] as u32) | ((buf[i + 1] as u32) << 8) | ((buf[i + 2] as u32) << 16)
        };
        let (ir, green, red, blue) = (channel(0), channel(3), channel(6), channel(9));

        Ok(LightMeasurement {
            ir,
            green,
            red,
            blue,
            raw_lux: green,
            lux: calculate_lux(ir, green, self.current_gain, self.current_res),
        })
    }

    async fn read_channel(&mut self, reg: u8) -> Result<u32, E> {
        let mut buf = [0u8; 3];
        self.i2c
            .write_read(self.address, &[reg], &mut buf)
            .await
            .map_err(Error::I2c)?;

        // Combine 3 bytes (LSB first)
        let val = (buf[0] as u32) | ((buf[1] as u32) << 8) | ((buf[2] as u32) << 16);
        Ok(val)
    }
}

fn calculate_lux(ir: u32, raw_lux: u32, gain: Gain, res: Resolution) -> f32 {
    if raw_lux == 0 {
        return 0.0;
    }
    let gain_factor = gain.factor();
    let int_factor = res.factor();

    // Basic lux formula: (0.8 * raw_lux) / (gain * int_time)
    let lux = (0.8 * raw_lux as f32) / (gain_factor * int_factor);

    // IR compensation factor: 1 - 0.033 * (IR / Green). The ratio is an integer
    // division, as in Arduino_LTR381RGB `getALS` (`ir/rawlux` on `int`s): it is 0
    // unless IR >= raw, so the correction is effectively off for normal light.
    let ratio = ir / raw_lux;
    let ratio_clamped = if ratio > 30 { 30 } else { ratio };
    let factor = 1.0 - 0.033 * ratio_clamped as f32;

    if factor < 0.0 { 0.0 } else { lux * factor }
}

fn rgb_to_hsl(r: u32, g: u32, b: u32) -> (f32, f32, f32) {
    // Normalization based on 16-bit resolution (default for Color readings)
    const MAX_VAL: f32 = 65534.0;

    let r_n = (r as f32).min(MAX_VAL) / MAX_VAL;
    let g_n = (g as f32).min(MAX_VAL) / MAX_VAL;
    let b_n = (b as f32).min(MAX_VAL) / MAX_VAL;

    let max = r_n.max(g_n).max(b_n);
    let min = r_n.min(g_n).min(b_n);
    let delta = max - min;

    let l = (max + min) / 2.0;
    let mut s = 0.0;
    let mut h = 0.0;

    if delta != 0.0 {
        s = if l > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };

        if max == r_n {
            h = (g_n - b_n) / delta + (if g_n < b_n { 6.0 } else { 0.0 });
        } else if max == g_n {
            h = (b_n - r_n) / delta + 2.0;
        } else {
            h = (r_n - g_n) / delta + 4.0;
        }
        h *= 60.0;
    }

    // Output scales: H(0-360), S(0-100), L(0-100)
    (h, s * 100.0, l * 100.0)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn test_calculate_lux() {
        // 18x gain, 16-bit (0.25 int_factor)
        // (0.8 * 1000) / (18 * 0.25) = 800 / 4.5 = 177.77
        let raw = 1000;
        let ir = 500;
        let lux = calculate_lux(ir, raw, Gain::Gain18x, Resolution::Res16Bit);
        // Integer ratio 500 / 1000 = 0, like Arduino_LTR381RGB: no IR correction.
        assert!((lux - 177.78).abs() < 0.01);
    }

    #[test]
    fn test_calculate_lux_ir_ratio_is_integer_like_arduino() {
        // ir >= raw: ratio 2, factor 1 - 0.033 * 2 = 0.934; 177.78 * 0.934 = 166.04.
        let lux = calculate_lux(2000, 1000, Gain::Gain18x, Resolution::Res16Bit);
        assert!((lux - 166.04).abs() < 0.01);
        // ir = 1999 still gives ratio 1: factor 0.967, 171.91.
        let lux = calculate_lux(1999, 1000, Gain::Gain18x, Resolution::Res16Bit);
        assert!((lux - 171.91).abs() < 0.01);
    }

    #[test]
    fn test_color_name_basic() {
        // Pure Red
        let cn = ColorName::from_rgb(65534, 0, 0);
        assert_eq!(cn.base, "RED");
        // S=100.0, L=50.0 -> VIVID RED
        assert_eq!(cn.saturation, Some("VERY VIVID"));
        assert_eq!(cn.lightness, None);

        // Pure Green
        let cn = ColorName::from_rgb(0, 65534, 0);
        assert_eq!(cn.base, "GREEN");

        // Gray
        let cn = ColorName::from_rgb(40000, 40000, 40000);
        assert_eq!(cn.base, "LIGHT GRAY");

        // Black
        let cn = ColorName::from_rgb(10, 10, 10);
        assert_eq!(cn.base, "BLACK");
    }

    /// Red-hued color at lightness 50% and the given saturation (percent).
    fn red_with_saturation(sat_percent: f32) -> (u32, u32, u32) {
        let s = sat_percent / 100.0;
        let r = ((1.0 + s) / 2.0 * 65534.0) as u32;
        let gb = ((1.0 - s) / 2.0 * 65534.0) as u32;
        (r, gb, gb)
    }

    #[test]
    fn test_color_name_saturation_cutoffs_match_arduino() {
        // Arduino_Modulino Modulino.h:861-864: s > 80 VERY VIVID, s > 60 VIVID.
        for (sat, expected) in [
            (59.0, None),
            (61.0, Some("VIVID")),
            (79.0, Some("VIVID")),
            (81.0, Some("VERY VIVID")),
            (97.0, Some("VERY VIVID")),
        ] {
            let (r, g, b) = red_with_saturation(sat);
            let (_, measured, l) = rgb_to_hsl(r, g, b);
            assert!(
                (measured - sat).abs() < 0.1,
                "built s={measured}, wanted {sat}"
            );
            assert!((l - 50.0).abs() < 0.1);

            let cn = ColorName::from_rgb(r, g, b);
            assert_eq!(cn.base, "RED");
            assert_eq!(cn.saturation, expected, "saturation {sat}");
        }
    }

    #[test]
    fn test_color_name_display_with_new_cutoffs() {
        let (r, g, b) = red_with_saturation(70.0);
        assert_eq!(
            std::format!("{}", ColorName::from_rgb(r, g, b)),
            "VIVID RED"
        );
    }
}
