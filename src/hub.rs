//! Modulino Hub driver.
//!
//! The Modulino Hub is based on the TCA9548A I2C multiplexer. It allows connecting
//! multiple Modulino modules (even those sharing the same I2C address) to different ports
//! (0 to 7) of the Hub.
//!
//! For more details, see:
//! - [Arduino Store Page](https://store-usa.arduino.cc/products/modulino-hub)
//! - [Official Hardware Documentation](https://docs.arduino.cc/hardware/modulino-hub/)

use crate::Result;
#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Default address for the TCA9548A multiplexer (0x70).
pub const DEFAULT_ADDRESS: u8 = crate::addresses::HUB;

/// Driver for the Modulino Hub (TCA9548A I2C multiplexer).
pub struct Hub<I2C> {
    i2c: I2C,
    address: u8,
}

impl<I2C, E> Hub<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new Hub instance with the default address (0x70).
    pub fn new(i2c: I2C) -> Self {
        Self::new_with_address(i2c, DEFAULT_ADDRESS)
    }

    /// Create a new Hub instance with a custom address.
    pub fn new_with_address(i2c: I2C, address: u8) -> Self {
        Self { i2c, address }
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
impl<I2C, E> Hub<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Select an active port channel (0 to 7).
    ///
    /// This enables the specified channel and disables all others.
    pub async fn select(&mut self, port: u8) -> Result<(), E> {
        if port >= 8 {
            return Err(crate::Error::InvalidParameter);
        }
        let control_byte = 1 << port;
        self.i2c
            .write(self.address, &[control_byte])
            .await
            .map_err(crate::Error::I2c)
    }

    /// Clear/deselect all port channels.
    ///
    /// This disables all I2C channels on the multiplexer.
    pub async fn clear(&mut self) -> Result<(), E> {
        self.i2c
            .write(self.address, &[0x00])
            .await
            .map_err(crate::Error::I2c)
    }
}

/// A helper representing a specific port of the Hub.
pub struct HubPort<'a, I2C> {
    hub: &'a mut Hub<I2C>,
    port: u8,
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
impl<'a, I2C, E> HubPort<'a, I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new HubPort.
    pub fn new(hub: &'a mut Hub<I2C>, port: u8) -> Self {
        Self { hub, port }
    }

    /// Enable this port channel on the multiplexer.
    pub async fn select(&mut self) -> Result<(), E> {
        self.hub.select(self.port).await
    }

    /// Disable all port channels on the multiplexer.
    pub async fn clear(&mut self) -> Result<(), E> {
        self.hub.clear().await
    }
}
