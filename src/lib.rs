//! # Modulino
//!
//! A hardware-agnostic, `no_std` Rust driver for Arduino Modulino breakout boards.
//!
//! This crate provides drivers for the following Modulino devices:
//!
//! - [`Buttons`] - Three-button module with LEDs
//! - [`Buzzer`] - Piezo speaker module
//! - [`Pixels`] - 8 RGB LED module (APA102-compatible)
//! - [`Distance`] - Time-of-Flight distance sensor (VL53L4CD)
//! - [`Movement`] - IMU module (LSM6DSOX accelerometer/gyroscope)
//! - [`Knob`] - Rotary encoder with button
//! - [`Thermo`] - Temperature and humidity sensor (HS3003 on boards before v0.5, SHT3x on v0.5 and later, auto-detected)
//! - [`Joystick`] - Analog joystick with button
//! - [`LatchRelay`] - Latching relay module
//! - [`Vibro`] - Vibration motor module
//! - [`LedMatrix`] - 12x8 LED matrix display
//! - [`Pressure`] - Barometric pressure and temperature sensor
//! - [`Light`] - RGB and ambient light sensor
//!
//! ## Example
//!
//! ```rust,ignore
//! use modulino::{Pixels, Color};
//!
//! // Create a Pixels instance with your I2C bus
//! let mut pixels = Pixels::new(i2c)?;
//!
//! // Set the first LED to red
//! pixels.set_color(0, Color::RED, 50)?;
//!
//! // Apply the changes
//! pixels.show()?;
//! ```
//!
//! ## Features
//!
//! - `defmt`: Enable `defmt` debug formatting for error types
//!
//! ## Hardware Requirements
//!
//! All Modulino devices communicate over I2C at 100kHz. They use the Qwiic/STEMMA QT
//! connector standard for easy daisy-chaining.

#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(missing_docs)]
#![deny(unsafe_code)]

#[cfg(feature = "blocking")]
mod buttons;
#[cfg(feature = "blocking")]
mod buzzer;
mod color;
#[cfg(feature = "blocking")]
mod distance;
mod error;
#[cfg(feature = "blocking")]
mod hub;
mod i2c_device;
#[cfg(feature = "blocking")]
mod joystick;
#[cfg(feature = "blocking")]
mod knob;
#[cfg(feature = "blocking")]
mod latch_relay;
#[cfg(feature = "blocking")]
mod led_matrix;
#[cfg(feature = "blocking")]
mod light;
#[cfg(feature = "blocking")]
mod motors;
#[cfg(feature = "blocking")]
mod movement;
#[cfg(feature = "blocking")]
mod opto_relay;
#[cfg(feature = "blocking")]
mod pixels;
#[cfg(feature = "blocking")]
mod pressure;
#[cfg(feature = "blocking")]
mod thermo;
mod vibro;

#[cfg(feature = "blocking")]
pub use buttons::{ButtonLed, ButtonState, Buttons};
#[cfg(feature = "blocking")]
pub use buzzer::{Buzzer, Note};
pub use color::Color;
#[cfg(feature = "blocking")]
pub use distance::Distance;
pub use error::{Error, Result};
#[cfg(feature = "blocking")]
pub use hub::{Hub, HubPort};
pub use i2c_device::I2cDevice;
#[cfg(feature = "blocking")]
pub use joystick::Joystick;
#[cfg(feature = "blocking")]
pub use knob::Knob;
#[cfg(feature = "blocking")]
pub use latch_relay::LatchRelay;
#[cfg(feature = "blocking")]
pub use led_matrix::{DisplayMode, LedMatrix};
#[cfg(feature = "blocking")]
pub use light::{Gain, Light, LightMeasurement, MeasurementRate, Resolution};
#[cfg(feature = "blocking")]
pub use motors::{DecayMode, Motors};
#[cfg(feature = "blocking")]
pub use movement::{Movement, MovementValues};
#[cfg(feature = "blocking")]
pub use opto_relay::OptoRelay;
#[cfg(feature = "blocking")]
pub use pixels::Pixels;
#[cfg(feature = "blocking")]
pub use pressure::Pressure;
#[cfg(feature = "blocking")]
pub use thermo::{Hs3003Error, Thermo, ThermoMeasurement, ThermoVariant};
pub use vibro::{PowerLevel, Vibro};

/// Default I2C addresses for Modulino devices.
///
/// These are the factory-default 7-bit I2C addresses. Some modules support
/// multiple addresses via hardware configuration (solder jumpers).
pub mod addresses {
    /// Default address for Modulino Buttons (0x7C >> 1 = 0x3E)
    pub const BUTTONS: u8 = 0x3E;

    /// Default address for Modulino Buzzer (0x3C >> 1 = 0x1E)
    pub const BUZZER: u8 = 0x1E;

    /// Default address for Modulino Pixels (0x6C >> 1 = 0x36)
    pub const PIXELS: u8 = 0x36;

    /// Default address for Modulino Distance
    pub const DISTANCE: u8 = 0x29;

    /// Default addresses for Modulino Movement (configurable via solder jumper)
    pub const MOVEMENT: [u8; 2] = [0x6A, 0x6B];

    /// Default addresses for Modulino Knob (two possible addresses)
    pub const KNOB: [u8; 2] = [0x3A, 0x3B]; // 0x74 >> 1, 0x76 >> 1

    /// Default address for Modulino Thermo before v0.5 (HS3003), and v0.5 when solder jumper SJ1 is set to `0x44`
    pub const THERMO: u8 = 0x44;

    /// Default address for Modulino Thermo v0.5 and later (GXHT30C)
    pub const THERMO_V2: u8 = 0x45;

    /// Default address for Modulino Joystick (0x58 >> 1 = 0x2C)
    pub const JOYSTICK: u8 = 0x2C;

    /// Default address for Modulino Latch Relay (0x04 >> 1 = 0x02)
    pub const LATCH_RELAY: u8 = 0x02;

    /// Default address for Modulino Opto Relay (0x28 >> 1 = 0x14)
    pub const OPTO_RELAY: u8 = 0x14;

    /// Default address for Modulino Vibro (0x70 >> 1 = 0x38)
    pub const VIBRO: u8 = 0x38;

    /// Default address for Modulino Light
    pub const LIGHT: u8 = 0x53;

    /// Default address for Modulino Pressure
    pub const PRESSURE: u8 = 0x5C;

    /// Default address for Modulino LED Matrix
    pub const LED_MATRIX: u8 = 0x39;

    /// Default address for Modulino Hub (0x70)
    pub const HUB: u8 = 0x70;

    /// Default address for Modulino Motors (0x48 >> 1 = 0x24)
    pub const MOTORS: u8 = 0x24;
}

/// Pinstrap address map for device type detection.
///
/// When reading from a Modulino with a microcontroller, the first byte
/// returned is always the pinstrap address, which identifies the device type.
pub mod pinstrap {
    /// Pinstrap address for Buzzer
    pub const BUZZER: u8 = 0x3C;

    /// Pinstrap address for Buttons
    pub const BUTTONS: u8 = 0x7C;

    /// Pinstrap addresses for Knob
    pub const KNOB: [u8; 2] = [0x76, 0x74];

    /// Pinstrap address for Pixels
    pub const PIXELS: u8 = 0x6C;

    /// Pinstrap address for Joystick
    pub const JOYSTICK: u8 = 0x58;

    /// Pinstrap address for Latch Relay
    pub const LATCH_RELAY: u8 = 0x04;

    /// Pinstrap address for Opto Relay
    pub const OPTO_RELAY: u8 = 0x28;

    /// Pinstrap address for Vibro
    pub const VIBRO: u8 = 0x70;

    /// Pinstrap address for Motors
    pub const MOTORS: u8 = 0x48;
}
