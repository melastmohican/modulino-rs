#![cfg(feature = "blocking")]

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::Light;

#[test]
fn test_light_init_and_read() {
    let addr = 0x53;
    let expectations = [
        // 1. init() -> Verify Part ID (0x06)
        I2cTransaction::write_read(addr, vec![0x06], vec![0xC2]), // 0xC0 expected in high nibble
        // 2. init() -> Clear status (0x07)
        I2cTransaction::write_read(addr, vec![0x07], vec![0x00]),
        // 3. init() -> Set gain (0x05) to Gain18x (0x04), three times: the first write after a
        // read is lost on the rp235x-hal (bench 24 Dec 2026)
        I2cTransaction::write(addr, vec![0x05, 0x04]),
        I2cTransaction::write(addr, vec![0x05, 0x04]),
        I2cTransaction::write(addr, vec![0x05, 0x04]),
        // 4. init() -> Set config (0x04) to Res16Bit (0x04) and Rate25ms (0x00) -> 0x40
        I2cTransaction::write(addr, vec![0x04, 0x40]),
        // 5. init() -> Enable (0x00) with RGB mode (0x06)
        I2cTransaction::write(addr, vec![0x00, 0x06]),
        // read(): wait for data ready (MAIN_STATUS bit 3), then one 12-byte read of
        // IR, green, red, blue
        I2cTransaction::write_read(addr, vec![0x07], vec![0x08]),
        I2cTransaction::write_read(
            addr,
            vec![0x0A],
            vec![
                0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C,
            ],
        ),
    ];

    let mut light = Light::new(I2cMock::new(&expectations));
    light.init().unwrap();

    let data = light.read().unwrap();

    // Value = buf[0] | buf[1]<<8 | buf[2]<<16
    assert_eq!(data.ir, 0x030201);
    assert_eq!(data.green, 0x060504);
    assert_eq!(data.red, 0x090807);
    assert_eq!(data.blue, 0x0C0B0A);

    light.release().done();
}
