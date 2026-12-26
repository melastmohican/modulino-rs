mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Error, Light};

/// Adds up the requested delays. Implements both the blocking and the async trait.
#[derive(Default)]
struct RecordingDelay {
    total_ns: u64,
}

impl embedded_hal::delay::DelayNs for RecordingDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.total_ns += u64::from(ns);
    }
}

impl embedded_hal_async::delay::DelayNs for RecordingDelay {
    async fn delay_ns(&mut self, ns: u32) {
        self.total_ns += u64::from(ns);
    }
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_init_and_read() {
    let addr = 0x53;
    let expectations = [
        // 1. init() -> Verify Part ID (0x06)
        I2cTransaction::write_read(addr, vec![0x06], vec![0xC2]), // 0xC0 expected in high nibble
        // 2. init() -> Clear status (0x07)
        I2cTransaction::write_read(addr, vec![0x07], vec![0x00]),
        // 3. init() -> Set gain (0x05) to Gain18x (0x04), once, after a 300 us pause: the first
        // write after a read is lost on the rp235x-hal (bench 24 Dec 2026)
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
    let mut delay = RecordingDelay::default();
    light.init(&mut delay).await.unwrap();
    // One pause of 300 us, before the gain write that follows the status read.
    assert_eq!(delay.total_ns, 300_000);

    let data = light.read().await.unwrap();

    // Value = buf[0] | buf[1]<<8 | buf[2]<<16
    assert_eq!(data.ir, 0x030201);
    assert_eq!(data.green, 0x060504);
    assert_eq!(data.red, 0x090807);
    assert_eq!(data.blue, 0x0C0B0A);

    light.release().done();
}

modulino_test!(test_light_init_and_read, light_init_and_read);

fn status(v: u8) -> I2cTransaction {
    I2cTransaction::write_read(0x53, vec![0x07], vec![v])
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_read() {
    // One status poll, then one 12-byte read: IR, green, red, blue (3 bytes each, LSB first).
    let expectations = [
        status(0x08),
        I2cTransaction::write_read(
            0x53,
            vec![0x0A],
            vec![
                0x01, 0x02, 0x00, 0x03, 0x04, 0x00, 0x05, 0x06, 0x00, 0x07, 0x08, 0x00,
            ],
        ),
    ];
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());

    let meas = light.read().await.unwrap();
    assert_eq!(meas.ir, 0x0201);
    assert_eq!(meas.green, 0x0403);
    assert_eq!(meas.red, 0x0605);
    assert_eq!(meas.blue, 0x0807);
    assert_eq!(meas.raw_lux, 0x0403);

    i2c.done();
}

modulino_test!(test_light_read, light_read);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_read_waits_for_data_ready() {
    // Bit 3 clear twice (status 0x10 and 0x00), then set; the 12-byte read follows.
    let expectations = [
        status(0x10),
        status(0x00),
        status(0x18),
        I2cTransaction::write_read(0x53, vec![0x0A], vec![0; 12]),
    ];
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());
    let meas = light.read().await.unwrap();
    assert_eq!(meas.lux, 0.0);
    i2c.done();
}

modulino_test!(
    test_light_read_waits_for_data_ready,
    light_read_waits_for_data_ready
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_read_times_out() {
    let expectations: Vec<I2cTransaction> = (0..5000).map(|_| status(0x00)).collect();
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());
    // `.await` inside a macro is not stripped in blocking mode, so bind the result first.
    let result = light.read().await;
    assert!(matches!(result, Err(Error::Timeout)));
    i2c.done();
}

modulino_test!(test_light_read_times_out, light_read_times_out);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_lux_uses_one_conversion() {
    // IR 34, green 1328 at 18x gain and 16 bit: 236.09 lux (Arduino bench value 236).
    let expectations = [
        status(0x08),
        I2cTransaction::write_read(
            0x53,
            vec![0x0A],
            vec![34, 0, 0, 0x30, 0x05, 0, 0, 0, 0, 0, 0, 0],
        ),
    ];
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());
    let lux = light.lux().await.unwrap();
    assert!((lux - 236.09).abs() < 0.01, "{lux}");
    i2c.done();
}

modulino_test!(
    test_light_lux_uses_one_conversion,
    light_lux_uses_one_conversion
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_read_reports_power_on_event() {
    // Bit 5 wins over bit 3: data after a reset is not valid.
    let expectations = [status(0x28)];
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());
    // `.await` inside a macro is not stripped in blocking mode, so bind the result first.
    let result = light.read().await;
    assert!(matches!(result, Err(Error::DeviceReset)));
    i2c.done();
}

modulino_test!(
    test_light_read_reports_power_on_event,
    light_read_reports_power_on_event
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn light_read_reports_power_on_event_while_polling() {
    let expectations = [status(0x00), status(0x20)];
    let mut i2c = I2cMock::new(&expectations);
    let mut light = Light::new(i2c.clone());
    // `.await` inside a macro is not stripped in blocking mode, so bind the result first.
    let result = light.read().await;
    assert!(matches!(result, Err(Error::DeviceReset)));
    i2c.done();
}

modulino_test!(
    test_light_read_reports_power_on_event_while_polling,
    light_read_reports_power_on_event_while_polling
);
