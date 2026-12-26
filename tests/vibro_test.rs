mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{PowerLevel, Vibro};

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn vibro_control() {
    let addr = 0x38;
    // Freq 1000 Hz, duration 0, power 0.
    let off_frame = vec![0xE8, 0x03, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];

    let expectations = [
        // 1. new() calls off(): the 12-byte frame with duration 0 and power 0. Arduino's 8 zero
        // bytes do not stop the motor (bench, Dec 2026).
        I2cTransaction::write(addr, off_frame.clone()),
        // 2. on(500ms, Medium)
        // Freq: 1000Hz (Default) = 0x000003E8 -> [E8, 03, 00, 00]
        // Duration: 500ms = 0x000001F4 -> [F4, 01, 00, 00]
        // Power: Medium = 35 = 0x23 -> [23, 00, 00, 00]
        I2cTransaction::write(
            addr,
            vec![
                0xE8, 0x03, 0x00, 0x00, 0xF4, 0x01, 0x00, 0x00, 0x23, 0x00, 0x00, 0x00,
            ],
        ),
        // 3. off(), the same frame
        I2cTransaction::write(addr, off_frame),
    ];

    let i2c = I2cMock::new(&expectations);
    let mut vibro = Vibro::new(i2c).await.unwrap();

    vibro.on(500, PowerLevel::Medium).await.unwrap();
    vibro.off().await.unwrap();

    vibro.release().done();
}

modulino_test!(test_vibro_control, vibro_control);
