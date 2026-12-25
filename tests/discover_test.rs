#![cfg(feature = "blocking")]

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{
    Buttons, Buzzer, Distance, Joystick, Knob, LatchRelay, LedMatrix, Light, Motors, Movement,
    OptoRelay, Pixels, Pressure, Vibro,
};

#[test]
fn test_discover_buttons() {
    let addr = 0x3E;
    let expectations = [
        // discover() does a 1-byte read to test if it ACKs
        I2cTransaction::read(addr, vec![0]),
    ];

    let mut i2c = I2cMock::new(&expectations);
    let detected_addr = Buttons::discover(&mut i2c).unwrap();
    assert_eq!(detected_addr, addr);
    i2c.done();
}

#[test]
fn test_discover_knob_first_addr() {
    let addr = 0x3A;
    let expectations = [
        // discover() tries first address in addresses::KNOB [0x3A, 0x3B]
        I2cTransaction::read(addr, vec![0]),
    ];

    let mut i2c = I2cMock::new(&expectations);
    let detected_addr = Knob::discover(&mut i2c).unwrap();
    assert_eq!(detected_addr, addr);
    i2c.done();
}

#[test]
fn test_discover_knob_second_addr() {
    let expectations = [
        // First address 0x3A fails to ACK
        I2cTransaction::read(0x3A, vec![0]).with_error(
            embedded_hal::i2c::ErrorKind::NoAcknowledge(
                embedded_hal::i2c::NoAcknowledgeSource::Address,
            ),
        ),
        // Second address 0x3B ACKs
        I2cTransaction::read(0x3B, vec![0]),
    ];

    let mut i2c = I2cMock::new(&expectations);
    let detected_addr = Knob::discover(&mut i2c).unwrap();
    assert_eq!(detected_addr, 0x3B);
    i2c.done();
}

#[test]
fn test_discover_fails() {
    let addr = 0x14; // OptoRelay default
    let expectations = [
        // Probes 0x14, fails
        I2cTransaction::read(addr, vec![0]).with_error(
            embedded_hal::i2c::ErrorKind::NoAcknowledge(
                embedded_hal::i2c::NoAcknowledgeSource::Address,
            ),
        ),
        // Final call to generate the typed error
        I2cTransaction::read(addr, vec![0]).with_error(
            embedded_hal::i2c::ErrorKind::NoAcknowledge(
                embedded_hal::i2c::NoAcknowledgeSource::Address,
            ),
        ),
    ];

    let mut i2c = I2cMock::new(&expectations);
    assert!(OptoRelay::discover(&mut i2c).is_err());
    i2c.done();
}

/// A bus that behaves like `rp235x-hal`: a zero-length write panics, anything else is NACKed.
struct NoEmptyWriteBus {
    probes: usize,
}

impl ErrorType for NoEmptyWriteBus {
    type Error = ErrorKind;
}

impl I2c for NoEmptyWriteBus {
    fn transaction(&mut self, _address: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        for op in ops.iter() {
            if let Operation::Write(buf) = op {
                assert!(!buf.is_empty(), "zero-length write on the bus");
            }
        }
        self.probes += 1;
        Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address))
    }
}

macro_rules! no_empty_write {
    ($($name:ident: $ty:ident),* $(,)?) => {
        #[test]
        fn discover_never_writes_zero_bytes() {
            $(
                let mut bus = NoEmptyWriteBus { probes: 0 };
                assert!($ty::<NoEmptyWriteBus>::discover(&mut bus).is_err(), stringify!($name));
                assert!(bus.probes > 0, stringify!($name));
            )*
        }
    };
}

no_empty_write!(
    buttons: Buttons, buzzer: Buzzer, distance: Distance, joystick: Joystick, knob: Knob,
    latch_relay: LatchRelay, led_matrix: LedMatrix, light: Light, motors: Motors,
    movement: Movement, opto_relay: OptoRelay, pixels: Pixels, pressure: Pressure, vibro: Vibro,
);
