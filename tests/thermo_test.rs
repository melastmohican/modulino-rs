use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::delay::NoopDelay;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Error, Thermo, ThermoVariant};

const V1: u8 = 0x44;
const V2: u8 = 0x45;
const STATUS_CMD: [u8; 2] = [0xF3, 0x2D];
const MEASURE_CMD: [u8; 2] = [0x24, 0x00];

/// Empty-write presence probe that ACKs.
fn ack(addr: u8) -> I2cTransaction {
    I2cTransaction::write(addr, vec![])
}

/// Empty-write presence probe that NACKs.
fn nack(addr: u8) -> I2cTransaction {
    I2cTransaction::write(addr, vec![]).with_error(ErrorKind::Other)
}

/// Status probe at 0x44 that gets `reply` back.
fn status_probe(reply: [u8; 3]) -> Vec<I2cTransaction> {
    vec![
        I2cTransaction::write(V1, STATUS_CMD.to_vec()),
        I2cTransaction::read(V1, reply.to_vec()),
    ]
}

#[test]
fn hs3003_detected_when_status_reply_fails_crc() {
    let mut expectations = vec![ack(V1)];
    expectations.extend(status_probe([0x00, 0x00, 0x00])); // CRC of 0x0000 is 0x81
                                                           // HS3003 read: trigger write, then 4 data bytes
    expectations.push(I2cTransaction::write(V1, vec![0x00]));
    expectations.push(I2cTransaction::read(V1, vec![0x1F, 0xFF, 0x66, 0x64]));

    let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    assert_eq!(thermo.address(), 0x44);

    let m = thermo.read(&mut NoopDelay::new()).unwrap();
    assert!((m.humidity - 50.0).abs() < 0.5, "humidity {}", m.humidity);
    // 0x6664 >> 2 = 6553 -> 6553 / 16383 * 165 - 40 = 26.0 C
    assert!((m.temperature - 26.0).abs() < 0.1, "temp {}", m.temperature);

    thermo.release().done();
}

#[test]
fn hs3003_used_when_status_command_is_rejected() {
    // An HS3003 that NACKs the 2-byte write must still work as before.
    let expectations = [
        ack(V1),
        I2cTransaction::write(V1, STATUS_CMD.to_vec()).with_error(ErrorKind::Other),
    ];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn hs3003_used_when_status_read_fails() {
    let expectations = [
        ack(V1),
        I2cTransaction::write(V1, STATUS_CMD.to_vec()),
        I2cTransaction::read(V1, vec![0, 0, 0]).with_error(ErrorKind::Other),
    ];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn hs3003_used_when_reserved_status_bits_are_set() {
    // 0x4000 with its correct CRC (0x08): the CRC passes, but bit 14 is reserved and always 0
    // on an SHT3x. HS3003 data that happens to pass the CRC must not be taken for an SHT3x.
    let mut expectations = vec![ack(V1)];
    expectations.extend(status_probe([0x40, 0x00, 0x08]));
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Hs3003);
    thermo.release().done();
}

#[test]
fn sht3x_detected_at_0x44() {
    // Power-on status word 0x8010 (alert pending, reset detected), CRC 0xE1
    let mut expectations = vec![ack(V1)];
    expectations.extend(status_probe([0x80, 0x10, 0xE1]));
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x44);
    thermo.release().done();
}

#[test]
fn sht3x_detected_at_0x45_when_0x44_does_not_ack() {
    let expectations = [nack(V1), ack(V2)];
    let thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x45);
    thermo.release().done();
}

#[test]
fn neither_address_acks_is_device_not_found() {
    let expectations = [nack(V1), nack(V2)];
    let mut i2c = I2cMock::new(&expectations);
    let result = Thermo::new(i2c.clone());
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

#[test]
fn sht3x_read_converts_raw_values() {
    // T raw 0x0000 (CRC 0x81) -> -45 C, RH raw 0xFFFF (CRC 0xAC) -> 100 %
    // second read: T raw 0xFFFF -> 130 C, RH raw 0x0000 -> 0 %
    let expectations = [
        nack(V1),
        ack(V2),
        I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
        I2cTransaction::read(V2, vec![0x00, 0x00, 0x81, 0xFF, 0xFF, 0xAC]),
        I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
        I2cTransaction::read(V2, vec![0xFF, 0xFF, 0xAC, 0x00, 0x00, 0x81]),
    ];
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
        let expectations = [
            nack(V1),
            ack(V2),
            I2cTransaction::write(V2, MEASURE_CMD.to_vec()),
            I2cTransaction::read(V2, reply),
        ];
        let mut thermo = Thermo::new(I2cMock::new(&expectations)).unwrap();
        let result = thermo.read(&mut NoopDelay::new());
        assert!(matches!(result, Err(Error::DataError)));
        thermo.release().done();
    }
}

#[test]
fn sht3x_read_at_0x44_uses_that_address() {
    let mut expectations = vec![ack(V1)];
    expectations.extend(status_probe([0x80, 0x10, 0xE1]));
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
    let expectations = [ack(V2)];
    let thermo = Thermo::new_with_address(I2cMock::new(&expectations), 0x45).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    assert_eq!(thermo.address(), 0x45);
    thermo.release().done();
}

#[test]
fn new_with_address_0x44_identifies_by_protocol() {
    let mut expectations = vec![ack(V1)];
    expectations.extend(status_probe([0x80, 0x10, 0xE1]));
    let thermo = Thermo::new_with_address(I2cMock::new(&expectations), 0x44).unwrap();
    assert_eq!(thermo.variant(), ThermoVariant::Sht3x);
    thermo.release().done();
}

#[test]
fn new_with_address_not_acking_is_device_not_found() {
    let expectations = [nack(V2)];
    let mut i2c = I2cMock::new(&expectations);
    let result = Thermo::new_with_address(i2c.clone(), 0x45);
    assert!(matches!(result, Err(Error::DeviceNotFound)));
    i2c.done();
}

#[test]
fn discover_probes_both_addresses() {
    let expectations = [nack(V1), ack(V2)];
    let mut i2c = I2cMock::new(&expectations);
    assert_eq!(Thermo::discover(&mut i2c).unwrap(), 0x45);
    i2c.done();
}
