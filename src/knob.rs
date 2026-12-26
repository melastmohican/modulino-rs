//! Modulino Knob driver.
//!
//! The Modulino Knob module is a rotary encoder with a push button.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Driver for the Modulino Knob module (rotary encoder).
///
/// # Example
///
/// ```rust,ignore
/// use modulino::Knob;
///
/// let mut knob = Knob::new(i2c)?;
///
/// // Set a range for the encoder value
/// knob.set_range(-100, 100);
///
/// loop {
///     knob.update()?;
///     
///     if knob.pressed() {
///         println!("Button pressed!");
///     }
///     
///     println!("Value: {}", knob.value());
/// }
/// ```
pub struct Knob<I2C> {
    device: I2cDevice<I2C>,
    value: i16,
    pressed: bool,
    range: Option<(i16, i16)>,
    bug_on_set: bool,
    last_position: i16,
    last_debounce_time: u32,
}

impl<I2C, E> Knob<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Get the I2C address.
    pub fn address(&self) -> u8 {
        self.device.address
    }

    /// Get the current encoder value.
    pub fn value(&self) -> i16 {
        self.value
    }

    /// Check if the button is currently pressed.
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// Set the value range for the encoder.
    ///
    /// The encoder value will be constrained to this range.
    /// Pass `None` to remove the range constraint.
    pub fn set_range(&mut self, min: i16, max: i16) {
        self.range = Some((min, max));

        // Constrain current value to new range
        if self.value < min {
            self.value = min;
        } else if self.value > max {
            self.value = max;
        }
    }

    /// Clear the range constraint.
    pub fn clear_range(&mut self) {
        self.range = None;
    }

    /// Get the current range, if set.
    pub fn range(&self) -> Option<(i16, i16)> {
        self.range
    }

    /// Get the rotation direction since the last update.
    ///
    /// Returns:
    /// - Positive value for clockwise rotation
    /// - Negative value for counter-clockwise rotation
    /// - 0 for no rotation
    pub fn rotation_delta(&self, previous_value: i16) -> i16 {
        // Handle wraparound
        let diff = self.value.wrapping_sub(previous_value);

        // Check for wraparound (if diff is too large, it wrapped)
        if !(-16384..=16384).contains(&diff) {
            diff.wrapping_add(i16::MIN)
        } else {
            diff
        }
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
impl<I2C, E> Knob<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new Knob instance with the default address.
    pub async fn new(i2c: I2C) -> Result<Self, E> {
        Self::new_with_address(i2c, addresses::KNOB[0]).await
    }

    /// Discover if a Knob module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = addresses::KNOB;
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

    /// Create a new Knob instance with a custom address.
    pub async fn new_with_address(i2c: I2C, address: u8) -> Result<Self, E> {
        let mut knob = Self {
            device: I2cDevice::new(i2c, address),
            value: 0,
            pressed: false,
            range: None,
            bug_on_set: false,
            last_position: 0,
            last_debounce_time: 0,
        };

        // Read initial state and detect firmware bug
        let (initial_val, pressed) = knob.read_data().await?;

        // Write 100 to test set/get compatibility
        knob.set_value_internal(100).await?;
        let (test_val, _) = knob.read_data().await?;
        if test_val != 100 {
            knob.bug_on_set = true;
            knob.set_value_internal(-initial_val).await?;
        } else {
            knob.set_value_internal(initial_val).await?;
        }

        knob.value = initial_val;
        knob.pressed = pressed;
        knob.last_position = initial_val;

        // Apply range constraints and final update
        knob.update().await?;

        Ok(knob)
    }

    /// Read the current encoder state from the device.
    async fn read_data(&mut self) -> Result<(i16, bool), E> {
        let mut buf = [0u8; 4]; // 1 pinstrap + 2 encoder + 1 button
        self.device.read(&mut buf).await?;

        // Skip first byte (pinstrap address)
        let raw_value = i16::from_le_bytes([buf[1], buf[2]]);
        let pressed = buf[3] != 0;

        Ok((raw_value, pressed))
    }

    /// Update the encoder state.
    ///
    /// This should be called periodically to read the latest values.
    /// Returns `true` if the state has changed.
    pub async fn update(&mut self) -> Result<bool, E> {
        let previous_value = self.value;
        let previous_pressed = self.pressed;

        let (mut new_value, new_pressed) = self.read_data().await?;

        // Apply range constraint if set
        if let Some((min, max)) = self.range {
            if new_value < min {
                new_value = min;
                self.set_value_internal(min).await?;
            } else if new_value > max {
                new_value = max;
                self.set_value_internal(max).await?;
            }
        }

        self.value = new_value;
        self.pressed = new_pressed;

        Ok(self.value != previous_value || self.pressed != previous_pressed)
    }

    /// Set the encoder value.
    pub async fn set_value(&mut self, value: i16) -> Result<(), E> {
        // Check range if set
        if let Some((min, max)) = self.range {
            if value < min || value > max {
                return Err(Error::OutOfRange);
            }
        }

        self.set_value_internal(value).await?;
        self.value = value;
        Ok(())
    }

    /// Internal method to set the encoder value on the device.
    async fn set_value_internal(&mut self, mut value: i16) -> Result<(), E> {
        if self.bug_on_set {
            value = -value;
        }
        let bytes = value.to_le_bytes();
        let data = [bytes[0], bytes[1], 0, 0];
        self.device.write(&data).await?;
        Ok(())
    }

    /// Reset the encoder value to 0.
    pub async fn reset(&mut self) -> Result<(), E> {
        self.set_value(0).await
    }

    /// Get the rotation direction since the last position with a 30ms debounce check.
    ///
    /// The user must provide the current timestamp in milliseconds.
    /// Returns:
    /// - `1` for clockwise rotation
    /// - `-1` for counter-clockwise rotation
    /// - `0` for no rotation or if within debounce period
    pub async fn direction(&mut self, now_ms: u32) -> Result<i8, E> {
        if now_ms.wrapping_sub(self.last_debounce_time) < 30 {
            return Ok(0);
        }

        self.update().await?;
        let current = self.value;
        let mut dir = 0;

        if current > self.last_position {
            dir = 1;
        } else if current < self.last_position {
            dir = -1;
        }

        if dir != 0 {
            self.last_debounce_time = now_ms;
            self.last_position = current;
        }

        Ok(dir)
    }
}
