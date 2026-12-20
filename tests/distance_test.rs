use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::Distance;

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
