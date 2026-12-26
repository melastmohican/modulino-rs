//! Modulino Latch Relay driver.
//!
//! The Modulino Latch Relay module is a latching relay that maintains its state
//! even when power is removed.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Driver for the Modulino Latch Relay module.
///
/// A latching relay maintains its state (on/off) even when power is removed.
///
/// # Example
///
/// ```rust,ignore
/// use modulino::LatchRelay;
///
/// let mut relay = LatchRelay::new(i2c)?;
///
/// // Turn on the relay
/// relay.on()?;
///
/// // Check state
/// if relay.is_on()? == Some(true) {
///     println!("Relay is ON");
/// }
///
/// // Turn off the relay
/// relay.off()?;
/// ```
pub struct LatchRelay<I2C> {
    device: I2cDevice<I2C>,
}

impl<I2C, E> LatchRelay<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new LatchRelay instance with the default address.
    pub fn new(i2c: I2C) -> Result<Self, E> {
        Self::new_with_address(i2c, addresses::LATCH_RELAY)
    }

    /// Create a new LatchRelay instance with a custom address.
    pub fn new_with_address(i2c: I2C, address: u8) -> Result<Self, E> {
        let relay = Self {
            device: I2cDevice::new(i2c, address),
        };
        Ok(relay)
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
impl<I2C, E> LatchRelay<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Discover if a LatchRelay module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::LATCH_RELAY];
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

    /// Turn the relay on.
    ///
    /// The module's firmware ignores a command that arrives while the relay is still switching.
    /// Bench (Pico 2, Dec 2026): commands 100 ms apart were dropped about half the time, 500 ms
    /// apart all landed. Leave about 500 ms between `on` and `off`.
    pub async fn on(&mut self) -> Result<(), E> {
        let data = [1u8, 0, 0];
        self.device.write(&data).await?;
        Ok(())
    }

    /// Turn the relay off.
    ///
    /// Leave about 500 ms between commands; see [`on`](Self::on).
    pub async fn off(&mut self) -> Result<(), E> {
        let data = [0u8, 0, 0];
        self.device.write(&data).await?;
        Ok(())
    }

    /// Set the relay state.
    pub async fn set(&mut self, on: bool) -> Result<(), E> {
        if on {
            self.on().await
        } else {
            self.off().await
        }
    }

    /// Toggle the relay state.
    pub async fn toggle(&mut self) -> Result<(), E> {
        match self.is_on().await? {
            Some(true) => self.off().await,
            _ => self.on().await,
        }
    }

    /// Check if the relay is currently on.
    ///
    /// Returns:
    /// - `Some(true)` if the relay is on
    /// - `Some(false)` if the relay is off
    /// - `None` if the state is unknown (e.g., after power cycle before first command)
    pub async fn is_on(&mut self) -> Result<Option<bool>, E> {
        let mut buf = [0u8; 4]; // 1 pinstrap + 3 status
        self.device.read(&mut buf).await?;

        // Skip first byte (pinstrap address)
        let status0 = buf[1];
        let status1 = buf[2];

        // If both are 0, state is unknown (maintained from before power off)
        if status0 == 0 && status1 == 0 {
            Ok(None)
        } else if status0 == 1 {
            Ok(Some(false)) // Relay is off
        } else {
            Ok(Some(true)) // Relay is on
        }
    }
}
