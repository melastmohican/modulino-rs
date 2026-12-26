mod support;

use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{
    Buttons, Buzzer, Distance, Joystick, Knob, LatchRelay, LedMatrix, Light, Motors, Movement,
    OptoRelay, Pixels, Pressure, Vibro,
};

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn discover_buttons() {
    let addr = 0x3E;
    let expectations = [
        // discover() does a 1-byte read to test if it ACKs
        I2cTransaction::read(addr, vec![0]),
    ];

    let mut i2c = I2cMock::new(&expectations);
    let detected_addr = Buttons::discover(&mut i2c).await.unwrap();
    assert_eq!(detected_addr, addr);
    i2c.done();
}

modulino_test!(test_discover_buttons, discover_buttons);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn discover_knob_first_addr() {
    let addr = 0x3A;
    let expectations = [
        // discover() tries first address in addresses::KNOB [0x3A, 0x3B]
        I2cTransaction::read(addr, vec![0]),
    ];

    let mut i2c = I2cMock::new(&expectations);
    let detected_addr = Knob::discover(&mut i2c).await.unwrap();
    assert_eq!(detected_addr, addr);
    i2c.done();
}

modulino_test!(test_discover_knob_first_addr, discover_knob_first_addr);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn discover_knob_second_addr() {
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
    let detected_addr = Knob::discover(&mut i2c).await.unwrap();
    assert_eq!(detected_addr, 0x3B);
    i2c.done();
}

modulino_test!(test_discover_knob_second_addr, discover_knob_second_addr);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn discover_fails() {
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
    let result = OptoRelay::discover(&mut i2c).await;
    assert!(result.is_err());
    i2c.done();
}

modulino_test!(test_discover_fails, discover_fails);

/// A bus that behaves like `rp235x-hal`: a zero-length write panics, anything else is NACKed.
struct NoEmptyWriteBus {
    probes: usize,
}

impl ErrorType for NoEmptyWriteBus {
    type Error = ErrorKind;
}

#[cfg(feature = "blocking")]
impl embedded_hal::i2c::I2c for NoEmptyWriteBus {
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

#[cfg(not(feature = "blocking"))]
impl embedded_hal_async::i2c::I2c for NoEmptyWriteBus {
    async fn transaction(
        &mut self,
        _address: u8,
        ops: &mut [Operation<'_>],
    ) -> Result<(), ErrorKind> {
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
        #[maybe_async_cfg::maybe(
            sync(feature = "blocking", keep_self),
            async(not(feature = "blocking"), keep_self)
        )]
        async fn discover_never_writes_zero_bytes_body() {
            $(
                let mut bus = NoEmptyWriteBus { probes: 0 };
                // `.await` inside a macro is not stripped in blocking mode: bind first.
                let result = $ty::<NoEmptyWriteBus>::discover(&mut bus).await;
                assert!(result.is_err(), stringify!($name));
                assert!(bus.probes > 0, stringify!($name));
            )*
        }

        modulino_test!(
            discover_never_writes_zero_bytes,
            discover_never_writes_zero_bytes_body
        );
    };
}

no_empty_write!(
    buttons: Buttons, buzzer: Buzzer, distance: Distance, joystick: Joystick, knob: Knob,
    latch_relay: LatchRelay, led_matrix: LedMatrix, light: Light, motors: Motors,
    movement: Movement, opto_relay: OptoRelay, pixels: Pixels, pressure: Pressure, vibro: Vibro,
);
