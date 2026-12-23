use embedded_hal::delay::DelayNs;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Distance, Error};

/// `init()` here never waits, so the delay does nothing.
struct NoDelay;

impl DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
}

// We skip init() in these tests because it requires mocking hundreds of writes.
// We assume the device is already initialized and test the read sequence.

/// Expected bus traffic of one `read_distance()` call:
/// STATUS (0x0089), SPAD_NB (0x008C), DISTANCE (0x0096), then clear interrupt (0x0086).
fn read_transactions(addr: u8, status: u8, spad_nb: [u8; 2], mm: [u8; 2]) -> Vec<I2cTransaction> {
    vec![
        I2cTransaction::write_read(addr, vec![0x00, 0x89], vec![status]),
        I2cTransaction::write_read(addr, vec![0x00, 0x8C], spad_nb.to_vec()),
        I2cTransaction::write_read(addr, vec![0x00, 0x96], mm.to_vec()),
        I2cTransaction::write(addr, vec![0x00, 0x86, 0x01]),
    ]
}

#[test]
fn test_distance_valid_reading() {
    let addr = 0x29;
    // raw status 9 = range valid, 16 SPADs (0x1000 / 256), 500 mm
    let expectations = read_transactions(addr, 0x09, [0x10, 0x00], [0x01, 0xF4]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance().unwrap(), Some(500));

    distance.release().done();
}

#[test]
fn test_distance_invalid_status_returns_none() {
    let addr = 0x29;
    // Raw 0x04 maps to API status 2 (signal below threshold) and 0x0C to 9 (wrap): not valid.
    // The distance bytes are still read and the interrupt cleared.
    let mut expectations = read_transactions(addr, 0x04, [0x10, 0x00], [0x01, 0xF4]);
    expectations.extend(read_transactions(addr, 0x0C, [0x10, 0x00], [0x01, 0xF4]));
    // Status 0 raw has no valid mapping (API status 255).
    expectations.extend(read_transactions(addr, 0x00, [0x10, 0x00], [0x01, 0xF4]));
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance().unwrap(), None);
    assert_eq!(distance.read_distance().unwrap(), None);
    assert_eq!(distance.read_distance().unwrap(), None);

    distance.release().done();
}

#[test]
fn test_distance_status_masks_upper_bits() {
    let addr = 0x29;
    // Only the low 5 bits are the status: 0xE9 & 0x1F = 9, valid.
    let expectations = read_transactions(addr, 0xE9, [0x10, 0x00], [0x00, 0x64]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance().unwrap(), Some(100));

    distance.release().done();
}

#[test]
fn test_distance_zero_spads_returns_none() {
    let addr = 0x29;
    // Valid raw status but SPAD count 0: the API forces status 255, so the reading is dropped.
    let expectations = read_transactions(addr, 0x09, [0x00, 0xFF], [0x01, 0xF4]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance().unwrap(), None);

    distance.release().done();
}

#[test]
fn test_distance_read_range_status_is_raw() {
    let addr = 0x29;
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x00, 0x89],
        vec![0xE9],
    )];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_range_status().unwrap(), 9);

    distance.release().done();
}

/// The VL53L4CD ULD default configuration, bytes for registers `0x2D..=0x87`.
///
/// Copied from `VL53L4CD_DEFAULT_CONFIGURATION` in STM32duino VL53L4CD `vl53l4cd_api.cpp`
/// (commit `b6ed0e2`), the table Arduino_Modulino loads. `0x64..=0x65` is the sigma threshold
/// (`0x00A0` = 90 mm) and `0x66..=0x67` the minimum count rate (`0x0080` = 1.0 MCPS).
const ST_ULD_CONFIGURATION: [u8; 91] = [
    0x12, 0x00, 0x00, 0x11, 0x02, 0x00, 0x02, 0x08, 0x00, 0x08, 0x10, 0x01, 0x01, 0x00, 0x00, 0x00,
    0x00, 0xFF, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x0B, 0x00, 0x00, 0x02, 0x14, 0x21,
    0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0xC8, 0x00, 0x00, 0x38, 0xFF, 0x01, 0x00, 0x08, 0x00,
    0x00, 0x01, 0xCC, 0x07, 0x01, 0xF1, 0x05, 0x00, 0xA0, 0x00, 0x80, 0x08, 0x38, 0x00, 0x00, 0x00,
    0x00, 0x0F, 0x89, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x07, 0x05, 0x06, 0x06, 0x00,
    0x00, 0x02, 0xC7, 0xFF, 0x9B, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
];

/// Expected bus traffic of `init()` with a sensor that boots at once and has data ready at once.
fn init_transactions(addr: u8) -> Vec<I2cTransaction> {
    let mut t = vec![
        // Chip id: IDENTIFICATION_MODEL_ID (0x010F) reads 0xEBAA, as the ST driver requires.
        I2cTransaction::write_read(addr, vec![0x01, 0x0F], vec![0xEB, 0xAA]),
        // Boot: FIRMWARE_SYSTEM_STATUS (0x00E5) reads 0x03.
        I2cTransaction::write_read(addr, vec![0x00, 0xE5], vec![0x03]),
    ];
    // Default configuration, one byte per write, registers 0x2D..=0x87.
    for (i, byte) in ST_ULD_CONFIGURATION.iter().enumerate() {
        t.push(I2cTransaction::write(
            addr,
            vec![0x00, 0x2D + i as u8, *byte],
        ));
    }
    t.extend([
        // Start VHV (SYSTEM_START 0x0087 = 0x40).
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x40]),
        // Data ready: GPIO_HV_MUX_CTRL polarity bit set, GPIO_TIO_HV_STATUS bit 0 clear.
        I2cTransaction::write_read(addr, vec![0x00, 0x30], vec![0x10]),
        I2cTransaction::write_read(addr, vec![0x00, 0x31], vec![0x00]),
        // Clear interrupt, stop ranging.
        I2cTransaction::write(addr, vec![0x00, 0x86, 0x01]),
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x00]),
        // VHV loop bound, 0x000B, 0x0024.
        I2cTransaction::write(addr, vec![0x00, 0x08, 0x09]),
        I2cTransaction::write(addr, vec![0x00, 0x0B, 0x00]),
        I2cTransaction::write(addr, vec![0x00, 0x24, 0x05, 0x00]),
        // Timing budget 20 ms: RANGE_CONFIG_A (0x005E) and B (0x0061).
        I2cTransaction::write(addr, vec![0x00, 0x5E, 0x00, 0x05]),
        I2cTransaction::write(addr, vec![0x00, 0x61, 0x00, 0x05]),
        // Inter-measurement 50 ms: 50 * 64 = 3200 = 0x0C80 at INTERMEASUREMENT_MS (0x006C).
        I2cTransaction::write(addr, vec![0x00, 0x6C, 0x00, 0x00, 0x0C, 0x80]),
    ]);
    t
}

/// `init()` must load the table Arduino loads and make no other write to `0x0081` or `0x004B`.
/// The mock fails on any extra, missing or reordered transaction.
#[test]
fn test_distance_init_loads_st_uld_table() {
    let addr = 0x29;
    let expectations = init_transactions(addr);
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = NoDelay;

    distance.init(&mut delay).unwrap();

    distance.release().done();
}

#[test]
fn test_st_uld_table_thresholds() {
    // Guards the copy above against a typo: sigma 0x00A0 (90 mm in 14.2 format), min rate 0x0080.
    assert_eq!(ST_ULD_CONFIGURATION[0x64 - 0x2D], 0x00);
    assert_eq!(ST_ULD_CONFIGURATION[0x65 - 0x2D], 0xA0);
    assert_eq!(ST_ULD_CONFIGURATION[0x66 - 0x2D], 0x00);
    assert_eq!(ST_ULD_CONFIGURATION[0x67 - 0x2D], 0x80);
    assert_eq!(ST_ULD_CONFIGURATION[0x81 - 0x2D], 0x9B);
}

/// ST `SensorInit` polls up to 1001 times (i = 0..=1000, one more read after the 1000th wait)
/// before it reports a timeout.
const POLLS_BEFORE_TIMEOUT: usize = 1001;

#[test]
fn test_distance_init_wrong_chip_id_is_device_not_found() {
    let addr = 0x29;
    // A VL53L4ED answers 0xEBAA too, but any other id (here 0x0000) is not a VL53L4CD.
    // Nothing else is written: the ST driver stops before the boot wait.
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x01, 0x0F],
        vec![0x00, 0x00],
    )];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    let result = distance.init(&mut NoDelay);

    assert!(matches!(result, Err(Error::DeviceNotFound)));
    distance.release().done();
}

#[test]
fn test_distance_init_boot_timeout() {
    let addr = 0x29;
    let mut expectations = vec![I2cTransaction::write_read(
        addr,
        vec![0x01, 0x0F],
        vec![0xEB, 0xAA],
    )];
    // FIRMWARE_SYSTEM_STATUS never reaches 0x03.
    for _ in 0..POLLS_BEFORE_TIMEOUT {
        expectations.push(I2cTransaction::write_read(
            addr,
            vec![0x00, 0xE5],
            vec![0x00],
        ));
    }
    let mut distance = Distance::new(I2cMock::new(&expectations));

    let result = distance.init(&mut NoDelay);

    assert!(matches!(result, Err(Error::Timeout)));
    distance.release().done();
}

#[test]
fn test_distance_init_data_ready_timeout_stops_ranging() {
    let addr = 0x29;
    let mut expectations = init_transactions(addr);
    // Keep the traffic up to and including "start VHV" (id, boot, 91 table writes, 0x87 = 0x40),
    // then the data-ready flag never comes: polarity bit set (0x10) and status bit 0 set.
    expectations.truncate(1 + 1 + 91 + 1);
    for _ in 0..POLLS_BEFORE_TIMEOUT {
        expectations.push(I2cTransaction::write_read(
            addr,
            vec![0x00, 0x30],
            vec![0x10],
        ));
        expectations.push(I2cTransaction::write_read(
            addr,
            vec![0x00, 0x31],
            vec![0x01],
        ));
    }
    // The driver stops ranging before it reports the timeout, so the sensor is not left running.
    expectations.push(I2cTransaction::write(addr, vec![0x00, 0x87, 0x00]));
    let mut distance = Distance::new(I2cMock::new(&expectations));

    let result = distance.init(&mut NoDelay);

    assert!(matches!(result, Err(Error::Timeout)));
    distance.release().done();
}
