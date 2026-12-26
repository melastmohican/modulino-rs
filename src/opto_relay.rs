//! Modulino Opto Relay driver.
//!
//! The Modulino Opto Relay module contains an optically isolated solid state relay.
//!
//! > [!WARNING]
//! > **EXPERIMENTAL**: This driver is a work-in-progress and has only been verified via
//! > unit tests using I2C mocks. It has NOT yet been tested on physical Modulino hardware.

use crate::i2c_device::probe;
use crate::{Error, I2cDevice, Result, addresses};
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Driver for the Modulino Opto Relay module.
pub struct OptoRelay<I2C> {
    device: I2cDevice<I2C>,
    is_on: bool,
}

impl<I2C, E> OptoRelay<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Get the I2C address.
    pub fn address(&self) -> u8 {
        self.device.address
    }

    /// Check if the relay is currently on.
    pub fn is_on(&self) -> bool {
        self.is_on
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
impl<I2C, E> OptoRelay<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new OptoRelay instance with the default address.
    pub async fn new(i2c: I2C) -> Result<Self, E> {
        Self::new_with_address(i2c, addresses::OPTO_RELAY).await
    }

    /// Discover if an OptoRelay module is connected.
    ///
    /// Probes the default/match addresses and returns the first one that ACKs.
    ///
    /// > [!WARNING]
    /// > **EXPERIMENTAL**: This feature is a work-in-progress and has NOT yet been tested on physical hardware.
    pub async fn discover(i2c: &mut I2C) -> Result<u8, E> {
        let addresses = [addresses::OPTO_RELAY];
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

    /// Create a new OptoRelay instance with a custom address.
    pub async fn new_with_address(i2c: I2C, address: u8) -> Result<Self, E> {
        let mut relay = Self {
            device: I2cDevice::new(i2c, address),
            is_on: false,
        };

        // Read initial state
        relay.update().await?;

        Ok(relay)
    }

    /// Turn on the opto relay.
    pub async fn on(&mut self) -> Result<(), E> {
        let data = [1u8, 0, 0];
        self.device.write(&data).await?;
        self.is_on = true;
        Ok(())
    }

    /// Turn off the opto relay.
    pub async fn off(&mut self) -> Result<(), E> {
        let data = [0u8, 0, 0];
        self.device.write(&data).await?;
        self.is_on = false;
        Ok(())
    }

    /// Set the opto relay state.
    pub async fn set(&mut self, on: bool) -> Result<(), E> {
        if on {
            self.on().await
        } else {
            self.off().await
        }
    }

    /// Toggle the opto relay state.
    pub async fn toggle(&mut self) -> Result<(), E> {
        self.set(!self.is_on).await
    }

    /// Update the opto relay state from the device.
    ///
    /// Returns `true` if the state has changed.
    pub async fn update(&mut self) -> Result<bool, E> {
        let previous = self.is_on;
        let mut buf = [0u8; 4]; // 1 pinstrap + 3 status
        self.device.read(&mut buf).await?;

        // Skip first byte (pinstrap address)
        self.is_on = buf[1] != 0;

        Ok(self.is_on != previous)
    }
}
