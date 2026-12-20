use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::delay::NoopDelay;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Error, Thermo, ThermoVariant};

const V1: u8 = 0x44;
const V2: u8 = 0x45;
const STATUS_CMD: [u8; 2] = [0xF3, 0x2D];
const MEASURE_CMD: [u8; 2] = [0x24, 0x00];

/// Status command write (its result is ignored by the driver).
fn status_write(addr: u8) -> I2cTransaction {
    I2cTransaction::write(addr, STATUS_CMD.to_vec())
}

/// Status reply read at `addr`.
fn status_read(addr: u8, reply: [u8; 3]) -> I2cTransaction {
    I2cTransaction::read(addr, reply.to_vec())
}

/// Status read that NACKs (nothing there, or not an SHT3x).
fn status_nack(addr: u8) -> I2cTransaction {
    I2cTransaction::read(addr, vec![0, 0, 0]).with_error(ErrorKind::Other)
}

/// 1-byte read presence probe for the HS3003 at 0x44 that ACKs.
fn hs3003_probe_ack(first_byte: u8) -> I2cTransaction {
    I2cTransaction::read(V1, vec![first_byte])
}

/// 1-byte read presence probe that NACKs.
fn probe_nack(addr: u8) -> I2cTransaction {
    I2cTransaction::read(addr, vec![0]).with_error(ErrorKind::Other)
}

/// Everything `new` does on a V1 board, with the bytes captured from real hardware on 20 Dec 2026:
/// the status command gets `[0x7F, 0xFF, 0xFF]` back (HS3003 data, bad CRC) and a 1-byte read ACKs.
fn v1_detection() -> Vec<I2cTransaction> {
    vec![
        status_write(V1),
        status_read(V1, [0x7F, 0xFF, 0xFF]),
        hs3003_probe_ack(0x1F),
    ]
}

#[test]
fn hs3003_detected_from_real_board_bytes() {
    let mut expectations = v1_detection();
    // HS3003 read: trigger write, then 4 data bytes (captured: 28 29 98 124)
    expectations.push(I2cTransaction::write(V1, vec![0x00]));
    expectations.push(I2cTransaction::read(V1, vec![0x1C, 0x1D, 0x62, 0x7C]));

    let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    assert_eq!(thermo.address(), 0x44);

    let m = thermo.read(&mut NoopDelay::new()).unwrap();
    // humidity 0x1C1D & 0x3FFF = 7197 -> 7197 / 16383 * 100 = 43.9 %
    assert!((m.humidity - 43.9).abs() < 0.1, "humidity {}", m.humidity);
    // temperature 0x627C >> 2 = 6303 -> 6303 / 16383 * 165 - 40 = 23.5 C
    assert!((m.temperature - 23.5).abs() < 0.1, "temp {}", m.temperature);

    thermo.release().done();
}

#[test]
fn hs3003_used_when_status_command_is_rejected() {
    // A failed status write and read: the 1-byte read still finds the HS3003.
    let expectations = [
        I2cTransaction::write(V1, STATUS_CMD.to_vec()).with_error(ErrorKind::Other),
        status_nack(V1),
        hs3003_probe_ack(0x1F),
    ];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn hs3003_used_when_reserved_status_bits_are_set() {
    // 0x4000 with its correct CRC (0x08): the CRC passes, but bit 14 is reserved and always 0
    // on an SHT3x. HS3003 data that happens to pass the CRC must not be taken for an SHT3x.
    let expectations = [
        status_write(V1),
        status_read(V1, [0x40, 0x00, 0x08]),
        hs3003_probe_ack(0x1F),
    ];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn sht3x_detected_at_0x44() {
    // Power-on status word 0x8010 (alert pending, reset detected), CRC 0xE1
    let expectations = [status_write(V1), status_read(V1, [0x80, 0x10, 0xE1])];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x44);
    thermo.release().done();
}

#[test]
fn sht3x_detected_at_0x45_when_0x44_is_empty() {
    // Nothing at 0x44 (reads NACK; the short write may even report Ok, as on rp235x-hal).
    let expectations = [
        status_write(V1),
        status_nack(V1),
        probe_nack(V1),
        status_write(V2),
        status_read(V2, [0x80, 0x10, 0xE1]),
    ];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x45);
    thermo.release().done();
}

#[test]
fn neither_address_answers_is_device_not_found() {
    let expectations = [
        status_write(V1),
        status_nack(V1),
        probe_nack(V1),
        status_write(V2),
        status_nack(V2),
    ];
    let mut i2c = I2cMock::new(&expectations);
    let result = Thermo::new(i2c.clone());
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

/// Everything `new` does when only a V2 board at 0x45 answers.
fn v2_detection() -> Vec<I2cTransaction> {
    vec![
        status_write(V1),
        status_nack(V1),
        probe_nack(V1),
        status_write(V2),
        status_read(V2, [0x80, 0x10, 0xE1]),
    ]
}

#[test]
fn sht3x_read_converts_raw_values() {
    // T raw 0x0000 (CRC 0x81) -> -45 C, RH raw 0xFFFF (CRC 0xAC) -> 100 %
    // second read: T raw 0xFFFF -> 130 C, RH raw 0x0000 -> 0 %
    let mut expectations = v2_detection();
    expectations.extend([
        I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
        I2cTransaction::read(V2, vec![0x00, 0x00, 0x81, 0xFF, 0xFF, 0xAC]),
        I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
        I2cTransaction::read(V2, vec![0xFF, 0xFF, 0xAC, 0x00, 0x00, 0x81]),
    ]);
    let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    let mut delay = NoopDelay::new();

    let m = thermo.read(&mut delay).unwrap();
    assert!(
        (m.temperature - -45.0).abs() < 0.01,
        "temp {}",
        m.temperature
    );
    assert!((m.humidity - 100.0).abs() < 0.01, "rh {}", m.humidity);

    let m = thermo.read(&mut delay).unwrap();
    assert!(
        (m.temperature - 130.0).abs() < 0.01,
        "temp {}",
        m.temperature
    );
    assert!(m.humidity.abs() < 0.01, "rh {}", m.humidity);

    thermo.release().done();
}

#[test]
fn sht3x_read_rejects_bad_crc() {
    for reply in [
        vec![0x00, 0x00, 0x00, 0xFF, 0xFF, 0xAC], // temperature CRC wrong
        vec![0x00, 0x00, 0x81, 0xFF, 0xFF, 0x00], // humidity CRC wrong
    ] {
        let mut expectations = v2_detection();
        expectations.extend([
            I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
            I2cTransaction::read(V2, reply),
        ]);
        let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
        let result = thermo.read(&mut NoopDelay::new());
        assert!(matches!(result, Err(Error::DataError)));
        thermo.release().done();
    }
}

#[test]
fn sht3x_read_at_0x44_uses_that_address() {
    let mut expectations = vec![status_write(V1), status_read(V1, [0x80, 0x10, 0xE1])];
    expectations.push(I2cTransaction::write(V1, MEASURE_CMD.to_vec()));
    expectations.push(I2cTransaction::read(
        V1,
        vec![0x00, 0x00, 0x81, 0x00, 0x00, 0x81],
    ));
    let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    let m = thermo.read(&mut NoopDelay::new()).unwrap();
    assert!((m.temperature - -45.0).abs() < 0.01);
    thermo.release().done();
}

#[test]
fn new_with_address_rejects_other_addresses_without_bus_traffic() {
    let mut i2c = I2cMock::new(&[]);
    for addr in [0x00, 0x40, 0x43, 0x46, 0x7F] {
        let result = Thermo::new_with_address(i2c.clone(), addr);
        assert!(matches!(result, Err(Error::InvalidParameter)), "{addr:#x}");
    }
    i2c.done();
}

#[test]
fn new_with_address_0x45_is_sht3x() {
    let expectations = [status_write(V2), status_read(V2, [0x80, 0x10, 0xE1])];
    let thermo = Thermo::new_with_address(I2cMock::new(&expectations), 0x45).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x45);
    thermo.release().done();
}

#[test]
fn new_with_address_0x44_identifies_by_protocol() {
    let expectations = [status_write(V1), status_read(V1, [0x80, 0x10, 0xE1])];
    let thermo = Thermo::new_with_address(I2cMock::new(&expectations), 0x44).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    thermo.release().done();

    let thermo = Thermo::new_with_address(I2cMock::new(&v1_detection()), 0x44).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn new_with_address_not_answering_is_device_not_found() {
    let expectations = [status_write(V2), status_nack(V2)];
    let mut i2c = I2cMock::new(&expectations);
    let result = Thermo::new_with_address(i2c.clone(), 0x45);
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

#[test]
fn discover_uses_the_same_detection() {
    let mut i2c = I2cMock::new(&v2_detection());
    assert_eq!(Thermo::discover(&mut i2c).unwrap(), 0x45);
    i2c.done();

    let mut i2c = I2cMock::new(&v1_detection());
    assert_eq!(Thermo::discover(&mut i2c).unwrap(), 0x44);
    i2c.done();
}

/// Bus wrapper that panics on a zero-length write, as `rp235x-hal` rejects them
/// (`InvalidWriteBufferLength`). Everything else is passed to the mock.
struct NoEmptyWrites(I2cMock);

impl embedded_hal::i2c::ErrorType for NoEmptyWrites {
    type Error = ErrorKind;
}

impl embedded_hal::i2c::I2c for NoEmptyWrites {
    fn write(&mut self, address: u8, write: &[u8]) -> Result<(), Self::Error> {
        assert!(!write.is_empty(), "zero-length write to {address:#x}");
        self.0.write(address, write)
    }

    fn read(&mut self, address: u8, read: &mut [u8]) -> Result<(), Self::Error> {
        self.0.read(address, read)
    }

    fn write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), Self::Error> {
        assert!(!write.is_empty(), "zero-length write to {address:#x}");
        self.0.write_read(address, write, read)
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [embedded_hal::i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        self.0.transaction(address, operations)
    }
}

#[test]
fn detection_never_sends_a_zero_length_write() {
    for expectations in [v1_detection(), v2_detection()] {
        let thermo = Thermo::new(NoEmptyWrites(I2cMock::new(&expectations))).unwrap();
        thermo.release().0.done();
    }
}
