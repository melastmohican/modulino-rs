#![cfg(feature = "blocking")]

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Error, Movement};

/// Register writes of Arduino_LSM6DSOX `begin()`, in order (LSM6DSOX.cpp:88-98), each followed
/// by a read-back of the same register.
fn init_transactions(addr: u8, who_am_i: u8) -> Vec<I2cTransaction> {
    let mut t = vec![I2cTransaction::write_read(addr, vec![0x0F], vec![who_am_i])];
    for (reg, val) in [(0x11, 0x4C), (0x10, 0x4A), (0x16, 0x00), (0x17, 0x09)] {
        // CTRL2_G 104 Hz 2000 dps, CTRL1_XL 104 Hz 4 g, CTRL7_G, CTRL8_XL
        t.push(I2cTransaction::write(addr, vec![reg, val]));
        t.push(I2cTransaction::write_read(addr, vec![reg], vec![val]));
    }
    t
}

#[test]
fn test_movement_init_writes_arduino_config() {
    let addr = 0x6A;
    let expectations = init_transactions(addr, 0x6C);
    let movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    movement.release().done();
}

#[test]
fn test_movement_accepts_who_am_i_0x69() {
    let addr = 0x6A;
    let expectations = init_transactions(addr, 0x69);
    let movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    movement.release().done();
}

#[test]
fn test_movement_rejects_unknown_who_am_i() {
    let addr = 0x6A;
    let expectations = [I2cTransaction::write_read(addr, vec![0x0F], vec![0x00])];
    let mut i2c = I2cMock::new(&expectations);
    let result = Movement::new(i2c.clone());
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

#[test]
fn test_movement_acceleration_scale_4g() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // raw 0x4000 = 16384 -> 16384 * 4 / 32768 = 2 g on X; Y = -0x4000 -> -2 g; Z = 0x2000 -> 1 g
    expectations.push(I2cTransaction::write_read(
        addr,
        vec![0x28],
        vec![0x00, 0x40, 0x00, 0xC0, 0x00, 0x20],
    ));
    let mut movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    let accel = movement.acceleration().unwrap();
    assert_eq!(accel.x, 2.0);
    assert_eq!(accel.y, -2.0);
    assert_eq!(accel.z, 1.0);
    movement.release().done();
}

#[test]
fn test_movement_gyro_scale_2000dps() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // raw 0x4000 = 16384 -> 16384 * 2000 / 32768 = 1000 dps on X; Y = 0x0100 = 256 -> 15.625 dps
    expectations.push(I2cTransaction::write_read(
        addr,
        vec![0x22],
        vec![0x00, 0x40, 0x00, 0x01, 0x00, 0x00],
    ));
    let mut movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    let gyro = movement.angular_velocity().unwrap();
    assert_eq!(gyro.x, 1000.0);
    assert_eq!(gyro.y, 15.625);
    assert_eq!(gyro.z, 0.0);
    movement.release().done();
}

#[test]
fn test_movement_data_ready_needs_accel_and_gyro() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // STATUS_REG (0x1E): neither, XLDA only, GDA only, both (other bits are ignored)
    for status in [0x00, 0x01, 0x02, 0x07] {
        expectations.push(I2cTransaction::write_read(addr, vec![0x1E], vec![status]));
    }
    let mut movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    assert!(!movement.data_ready().unwrap());
    assert!(!movement.data_ready().unwrap());
    assert!(!movement.data_ready().unwrap());
    assert!(movement.data_ready().unwrap());
    movement.release().done();
}

#[test]
fn test_movement_init_retries_a_dropped_write() {
    // rp235x-hal dropped the first write after WHO_AM_I: CTRL2_G read back 0x00, then stuck.
    let addr = 0x6A;
    let mut expectations = vec![
        I2cTransaction::write_read(addr, vec![0x0F], vec![0x6C]),
        I2cTransaction::write(addr, vec![0x11, 0x4C]),
        I2cTransaction::write_read(addr, vec![0x11], vec![0x00]),
        I2cTransaction::write(addr, vec![0x11, 0x4C]),
        I2cTransaction::write_read(addr, vec![0x11], vec![0x4C]),
    ];
    for (reg, val) in [(0x10, 0x4A), (0x16, 0x00), (0x17, 0x09)] {
        expectations.push(I2cTransaction::write(addr, vec![reg, val]));
        expectations.push(I2cTransaction::write_read(addr, vec![reg], vec![val]));
    }
    let movement = Movement::new(I2cMock::new(&expectations)).unwrap();
    movement.release().done();
}

#[test]
fn test_movement_init_fails_when_write_never_sticks() {
    let addr = 0x6A;
    let mut expectations = vec![I2cTransaction::write_read(addr, vec![0x0F], vec![0x6C])];
    for _ in 0..3 {
        expectations.push(I2cTransaction::write(addr, vec![0x11, 0x4C]));
        expectations.push(I2cTransaction::write_read(addr, vec![0x11], vec![0x00]));
    }
    let mut i2c = I2cMock::new(&expectations);
    let result = Movement::new(i2c.clone());
    assert!(matches!(result, Err(Error::DataError)));
    i2c.done();
}
