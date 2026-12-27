mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Error, Movement};

const CONFIG: [(u8, u8); 4] = [(0x11, 0x4C), (0x10, 0x4A), (0x16, 0x00), (0x17, 0x09)];

/// Register writes of Arduino_LSM6DSOX `begin()`, in order (LSM6DSOX.cpp:88-98), each written
/// twice back to back (a write after a read is lost on rp235x-hal), then all four read back.
fn init_transactions(addr: u8, who_am_i: u8) -> Vec<I2cTransaction> {
    let mut t = vec![I2cTransaction::write_read(addr, vec![0x0F], vec![who_am_i])];
    for (reg, val) in CONFIG {
        // CTRL2_G 104 Hz 2000 dps, CTRL1_XL 104 Hz 4 g, CTRL7_G, CTRL8_XL
        t.push(I2cTransaction::write(addr, vec![reg, val]));
        t.push(I2cTransaction::write(addr, vec![reg, val]));
    }
    for (reg, val) in CONFIG {
        t.push(I2cTransaction::write_read(addr, vec![reg], vec![val]));
    }
    t
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_init_writes_arduino_config() {
    let addr = 0x6A;
    let expectations = init_transactions(addr, 0x6C);
    let movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    movement.release().done();
}

modulino_test!(
    test_movement_init_writes_arduino_config,
    movement_init_writes_arduino_config
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_accepts_who_am_i_0x69() {
    let addr = 0x6A;
    let expectations = init_transactions(addr, 0x69);
    let movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    movement.release().done();
}

modulino_test!(
    test_movement_accepts_who_am_i_0x69,
    movement_accepts_who_am_i_0x69
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_rejects_unknown_who_am_i() {
    let addr = 0x6A;
    let expectations = [I2cTransaction::write_read(addr, vec![0x0F], vec![0x00])];
    let mut i2c = I2cMock::new(&expectations);
    let result = Movement::new(i2c.clone()).await;
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

modulino_test!(
    test_movement_rejects_unknown_who_am_i,
    movement_rejects_unknown_who_am_i
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_acceleration_scale_4g() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // raw 0x4000 = 16384 -> 16384 * 4 / 32768 = 2 g on X; Y = -0x4000 -> -2 g; Z = 0x2000 -> 1 g
    expectations.push(I2cTransaction::write_read(
        addr,
        vec![0x28],
        vec![0x00, 0x40, 0x00, 0xC0, 0x00, 0x20],
    ));
    let mut movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    let accel = movement.acceleration().await.unwrap();
    assert_eq!(accel.x, 2.0);
    assert_eq!(accel.y, -2.0);
    assert_eq!(accel.z, 1.0);
    movement.release().done();
}

modulino_test!(
    test_movement_acceleration_scale_4g,
    movement_acceleration_scale_4g
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_gyro_scale_2000dps() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // raw 0x4000 = 16384 -> 16384 * 2000 / 32768 = 1000 dps on X; Y = 0x0100 = 256 -> 15.625 dps
    expectations.push(I2cTransaction::write_read(
        addr,
        vec![0x22],
        vec![0x00, 0x40, 0x00, 0x01, 0x00, 0x00],
    ));
    let mut movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    let gyro = movement.angular_velocity().await.unwrap();
    assert_eq!(gyro.x, 1000.0);
    assert_eq!(gyro.y, 15.625);
    assert_eq!(gyro.z, 0.0);
    movement.release().done();
}

modulino_test!(
    test_movement_gyro_scale_2000dps,
    movement_gyro_scale_2000dps
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_data_ready_needs_accel_and_gyro() {
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // STATUS_REG (0x1E): neither, XLDA only, GDA only, both (other bits are ignored)
    for status in [0x00, 0x01, 0x02, 0x07] {
        expectations.push(I2cTransaction::write_read(addr, vec![0x1E], vec![status]));
    }
    let mut movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    assert!(!movement.data_ready().await.unwrap());
    assert!(!movement.data_ready().await.unwrap());
    assert!(!movement.data_ready().await.unwrap());
    assert!(movement.data_ready().await.unwrap());
    movement.release().done();
}

modulino_test!(
    test_movement_data_ready_needs_accel_and_gyro,
    movement_data_ready_needs_accel_and_gyro
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_init_retries_a_dropped_write() {
    // A register that reads back wrong is written twice again and read once more.
    let addr = 0x6A;
    let mut expectations = init_transactions(addr, 0x6C);
    // Replace the read-back of CTRL2_G (the first one) with a miss, then a retry that sticks.
    let first_read = 1 + 2 * CONFIG.len();
    expectations[first_read] = I2cTransaction::write_read(addr, vec![0x11], vec![0x00]);
    expectations.insert(
        first_read + 1,
        I2cTransaction::write(addr, vec![0x11, 0x4C]),
    );
    expectations.insert(
        first_read + 2,
        I2cTransaction::write(addr, vec![0x11, 0x4C]),
    );
    expectations.insert(
        first_read + 3,
        I2cTransaction::write_read(addr, vec![0x11], vec![0x4C]),
    );
    let movement = Movement::new(I2cMock::new(&expectations)).await.unwrap();
    movement.release().done();
}

modulino_test!(
    test_movement_init_retries_a_dropped_write,
    movement_init_retries_a_dropped_write
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn movement_init_fails_when_write_never_sticks() {
    let addr = 0x6A;
    let mut expectations = vec![I2cTransaction::write_read(addr, vec![0x0F], vec![0x6C])];
    for (reg, val) in CONFIG {
        expectations.push(I2cTransaction::write(addr, vec![reg, val]));
        expectations.push(I2cTransaction::write(addr, vec![reg, val]));
    }
    // CTRL2_G reads back 0x00 every time: the first read, then 3 retries (two writes and a
    // read each).
    expectations.push(I2cTransaction::write_read(addr, vec![0x11], vec![0x00]));
    for _ in 0..3 {
        expectations.push(I2cTransaction::write(addr, vec![0x11, 0x4C]));
        expectations.push(I2cTransaction::write(addr, vec![0x11, 0x4C]));
        expectations.push(I2cTransaction::write_read(addr, vec![0x11], vec![0x00]));
    }
    let mut i2c = I2cMock::new(&expectations);
    let result = Movement::new(i2c.clone()).await;
    assert!(matches!(result, Err(Error::DataError)));
    i2c.done();
}

modulino_test!(
    test_movement_init_fails_when_write_never_sticks,
    movement_init_fails_when_write_never_sticks
);
