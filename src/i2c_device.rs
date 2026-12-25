//! I2C Device helper.
//!
//! This module provides a helper struct `I2cDevice` that wraps an I2C bus
//! and a device address, providing common methods for register-based communication.

#[cfg(feature = "blocking")]
use embedded_hal::i2c::I2c;
#[cfg(not(feature = "blocking"))]
use embedded_hal_async::i2c::I2c;

/// Helper struct for I2C operations.
pub struct I2cDevice<I2C> {
    /// The I2C bus.
    pub i2c: I2C,
    /// The device address.
    pub address: u8,
}

impl<I2C, E> I2cDevice<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Create a new I2cDevice.
    pub fn new(i2c: I2C, address: u8) -> Self {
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
impl<I2C, E> I2cDevice<I2C>
where
    I2C: I2c<Error = E>,
{
    /// Write bytes to the device.
    pub async fn write(&mut self, data: &[u8]) -> Result<(), E> {
        self.i2c.write(self.address, data).await
    }

    /// Read bytes from the device.
    pub async fn read(&mut self, buf: &mut [u8]) -> Result<(), E> {
        self.i2c.read(self.address, buf).await
    }

    /// Write bytes and then read bytes (Repeated Start).
    pub async fn write_read(&mut self, write: &[u8], read: &mut [u8]) -> Result<(), E> {
        self.i2c.write_read(self.address, write, read).await
    }

    /// Write a byte to an 8-bit register.
    pub async fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), E> {
        self.write(&[reg, value]).await
    }

    /// Read a byte from an 8-bit register.
    pub async fn read_reg(&mut self, reg: u8) -> Result<u8, E> {
        let mut buf = [0u8; 1];
        self.write_read(&[reg], &mut buf).await?;
        Ok(buf[0])
    }

    /// Read multiple bytes starting from an 8-bit register.
    pub async fn read_regs(&mut self, reg: u8, buf: &mut [u8]) -> Result<(), E> {
        self.write_read(&[reg], buf).await
    }

    /// Write a byte to a 16-bit register (Big Endian address).
    pub async fn write_reg16_u8(&mut self, reg: u16, value: u8) -> Result<(), E> {
        let reg_bytes = reg.to_be_bytes();
        self.write(&[reg_bytes[0], reg_bytes[1], value]).await
    }

    /// Write a 16-bit value to a 16-bit register (Big Endian address and value).
    pub async fn write_reg16_u16(&mut self, reg: u16, value: u16) -> Result<(), E> {
        let reg_bytes = reg.to_be_bytes();
        let val_bytes = value.to_be_bytes();
        self.write(&[reg_bytes[0], reg_bytes[1], val_bytes[0], val_bytes[1]])
            .await
    }

    /// Write a 32-bit value to a 16-bit register (Big Endian address and value).
    pub async fn write_reg16_u32(&mut self, reg: u16, value: u32) -> Result<(), E> {
        let reg_bytes = reg.to_be_bytes();
        let val_bytes = value.to_be_bytes();
        self.write(&[
            reg_bytes[0],
            reg_bytes[1],
            val_bytes[0],
            val_bytes[1],
            val_bytes[2],
            val_bytes[3],
        ])
        .await
    }

    /// Read a byte from a 16-bit register (Big Endian address).
    pub async fn read_reg16_u8(&mut self, reg: u16) -> Result<u8, E> {
        let reg_bytes = reg.to_be_bytes();
        // Use write_read (Repeated Start) if possible,
        // but some devices might prefer write then read.
        // We'll stick to write_read as it's more standard for register reading.
        let mut buf = [0u8; 1];
        self.write_read(&reg_bytes, &mut buf).await?;
        Ok(buf[0])
    }

    /// Read a 16-bit value from a 16-bit register (Big Endian address and value).
    pub async fn read_reg16_u16(&mut self, reg: u16) -> Result<u16, E> {
        let reg_bytes = reg.to_be_bytes();
        let mut buf = [0u8; 2];
        self.write_read(&reg_bytes, &mut buf).await?;
        Ok(u16::from_be_bytes(buf))
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
/// Check whether a device ACKs at `address`, using a 1-byte read.
///
/// `discover()` uses this instead of a zero-length write: some HALs (`rp235x-hal`) reject an
/// empty write buffer with `InvalidWriteBufferLength` before anything reaches the bus.
pub(crate) async fn probe<I2C: I2c>(i2c: &mut I2C, address: u8) -> Result<(), I2C::Error> {
    let mut byte = [0u8; 1];
    i2c.read(address, &mut byte).await
}
