#![cfg(feature = "blocking")]

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::Pressure;

/// Adds up the requested delays.
#[derive(Default)]
struct RecordingDelay {
    total_ns: u64,
}

impl embedded_hal::delay::DelayNs for RecordingDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.total_ns += u64::from(ns);
    }
}

#[test]
fn test_pressure_init_and_read() {
    let addr = 0x5C;
    let expectations = [
        // init() -> WHO_AM_I (0x0F)
        I2cTransaction::write_read(addr, vec![0x0F], vec![0xB1]),
        // init() -> CTRL_REG1 (0x10) = 0x22 (10Hz, BDU), once, after a 300 us pause: the write
        // follows a write_read, which lost the write on the rp235x-hal for Distance and Light
        I2cTransaction::write(addr, vec![0x10, 0x22]),
        // pressure() -> OUT_P_XL (0x28)
        I2cTransaction::write_read(addr, vec![0x28], vec![0x00, 0x00, 0x01]), // raw = 0x010000 = 65536
        // temperature() -> OUT_T_L (0x2B)
        I2cTransaction::write_read(addr, vec![0x2B], vec![0xE8, 0x03]), // raw = 0x03E8 = 1000
    ];

    let mut sensor = Pressure::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();
    sensor.init(&mut delay).unwrap();
    assert_eq!(delay.total_ns, 300_000);

    // 65536 / 40960.0 = 1.6 kPa (dummy value)
    assert_eq!(sensor.pressure().unwrap(), 65536.0 / 40960.0);

    // 1000 / 100.0 = 10.0 °C
    assert_eq!(sensor.temperature().unwrap(), 10.0);

    sensor.release().done();
}

#[test]
fn test_pressure_hpa_is_ten_times_kpa() {
    let addr = 0x5C;
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x28],
        vec![0x00, 0x00, 0x01], // raw = 65536
    )];

    let mut sensor = Pressure::new(I2cMock::new(&expectations));

    // 65536 / 40960.0 * 10.0 = 16.0 hPa
    let hpa = sensor.pressure_hpa().unwrap();
    assert!((hpa - 16.0).abs() < 1e-4, "got {hpa}");

    sensor.release().done();
}

#[test]
fn test_pressure_realistic_sea_level() {
    let addr = 0x5C;
    let expectations = [
        // raw = 0x3F5000 = 4_149_248 -> 101.3 kPa
        I2cTransaction::write_read(addr, vec![0x28], vec![0x00, 0x50, 0x3F]),
        I2cTransaction::write_read(addr, vec![0x28], vec![0x00, 0x50, 0x3F]),
    ];

    let mut sensor = Pressure::new(I2cMock::new(&expectations));

    let kpa = sensor.pressure().unwrap();
    assert!((kpa - 101.3).abs() < 1e-3, "got {kpa}");
    let hpa = sensor.pressure_hpa().unwrap();
    assert!((hpa - 1013.0).abs() < 1e-2, "got {hpa}");

    sensor.release().done();
}
