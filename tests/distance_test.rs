mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::{Distance, Error};

/// Does not wait, so the delay does nothing.
struct NoDelay;

impl embedded_hal::delay::DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
}

impl embedded_hal_async::delay::DelayNs for NoDelay {
    async fn delay_ns(&mut self, _ns: u32) {}
}

/// Adds up the requested delays, to check the pause before a write that follows a read.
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

/// The pause before a write that follows a read: 300 us.
const GAP_NS: u64 = 300_000;

// We skip init() in these tests because it requires mocking hundreds of writes.
// We assume the device is already initialized and test the read sequence.

/// Expected bus traffic of one `read_distance()` call:
/// STATUS (0x0089), SPAD_NB (0x008C), DISTANCE (0x0096), then clear interrupt (0x0086).
fn read_transactions(addr: u8, status: u8, spad_nb: [u8; 2], mm: [u8; 2]) -> Vec<I2cTransaction> {
    vec![
        I2cTransaction::write_read(addr, vec![0x00, 0x89], vec![status]),
        I2cTransaction::write_read(addr, vec![0x00, 0x8C], spad_nb.to_vec()),
        I2cTransaction::write_read(addr, vec![0x00, 0x96], mm.to_vec()),
        // Written once, after a 300 us pause: a write right after a read is lost on rp235x-hal.
        I2cTransaction::write(addr, vec![0x00, 0x86, 0x01]),
    ]
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_valid_reading() {
    let addr = 0x29;
    // raw status 9 = range valid, 16 SPADs (0x1000 / 256), 500 mm
    let expectations = read_transactions(addr, 0x09, [0x10, 0x00], [0x01, 0xF4]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(
        distance.read_distance(&mut NoDelay).await.unwrap(),
        Some(500)
    );

    distance.release().done();
}

modulino_test!(test_distance_valid_reading, distance_valid_reading);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_invalid_status_returns_none() {
    let addr = 0x29;
    // Raw 0x04 maps to API status 2 (signal below threshold) and 0x0C to 9 (wrap): not valid.
    // The distance bytes are still read and the interrupt cleared.
    let mut expectations = read_transactions(addr, 0x04, [0x10, 0x00], [0x01, 0xF4]);
    expectations.extend(read_transactions(addr, 0x0C, [0x10, 0x00], [0x01, 0xF4]));
    // Status 0 raw has no valid mapping (API status 255).
    expectations.extend(read_transactions(addr, 0x00, [0x10, 0x00], [0x01, 0xF4]));
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance(&mut NoDelay).await.unwrap(), None);
    assert_eq!(distance.read_distance(&mut NoDelay).await.unwrap(), None);
    assert_eq!(distance.read_distance(&mut NoDelay).await.unwrap(), None);

    distance.release().done();
}

modulino_test!(
    test_distance_invalid_status_returns_none,
    distance_invalid_status_returns_none
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_status_masks_upper_bits() {
    let addr = 0x29;
    // Only the low 5 bits are the status: 0xE9 & 0x1F = 9, valid.
    let expectations = read_transactions(addr, 0xE9, [0x10, 0x00], [0x00, 0x64]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(
        distance.read_distance(&mut NoDelay).await.unwrap(),
        Some(100)
    );

    distance.release().done();
}

modulino_test!(
    test_distance_status_masks_upper_bits,
    distance_status_masks_upper_bits
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_zero_spads_returns_none() {
    let addr = 0x29;
    // Valid raw status but SPAD count 0: the API forces status 255, so the reading is dropped.
    let expectations = read_transactions(addr, 0x09, [0x00, 0xFF], [0x01, 0xF4]);
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_distance(&mut NoDelay).await.unwrap(), None);

    distance.release().done();
}

modulino_test!(
    test_distance_zero_spads_returns_none,
    distance_zero_spads_returns_none
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_read_range_status_is_raw() {
    let addr = 0x29;
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x00, 0x89],
        vec![0xE9],
    )];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    assert_eq!(distance.read_range_status().await.unwrap(), 9);

    distance.release().done();
}

modulino_test!(
    test_distance_read_range_status_is_raw,
    distance_read_range_status_is_raw
);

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
        // Clear interrupt (it follows reads, so after a pause), stop ranging.
        I2cTransaction::write(addr, vec![0x00, 0x86, 0x01]),
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x00]),
        // VHV loop bound, 0x000B, 0x0024.
        I2cTransaction::write(addr, vec![0x00, 0x08, 0x09]),
        I2cTransaction::write(addr, vec![0x00, 0x0B, 0x00]),
        I2cTransaction::write(addr, vec![0x00, 0x24, 0x05, 0x00]),
    ]);
    // Range timing 20 ms, continuous, as Arduino_Modulino sets it (`setRangeTiming(20, 0)`).
    t.extend(set_range_timing_continuous(addr, 0, 0x01B2, 0x01EE));
    t
}

/// `init()` must load the table Arduino loads and make no other write to `0x0081` or `0x004B`.
/// The mock fails on any extra, missing or reordered transaction.
#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_loads_st_uld_table() {
    let addr = 0x29;
    let expectations = init_transactions(addr);
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = NoDelay;

    distance.init(&mut delay).await.unwrap();

    distance.release().done();
}

modulino_test!(
    test_distance_init_loads_st_uld_table,
    distance_init_loads_st_uld_table
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn st_uld_table_thresholds() {
    // Guards the copy above against a typo: sigma 0x00A0 (90 mm in 14.2 format), min rate 0x0080.
    assert_eq!(ST_ULD_CONFIGURATION[0x64 - 0x2D], 0x00);
    assert_eq!(ST_ULD_CONFIGURATION[0x65 - 0x2D], 0xA0);
    assert_eq!(ST_ULD_CONFIGURATION[0x66 - 0x2D], 0x00);
    assert_eq!(ST_ULD_CONFIGURATION[0x67 - 0x2D], 0x80);
    assert_eq!(ST_ULD_CONFIGURATION[0x81 - 0x2D], 0x9B);
}

modulino_test!(test_st_uld_table_thresholds, st_uld_table_thresholds);

/// ST `SensorInit` polls up to 1001 times (i = 0..=1000, one more read after the 1000th wait)
/// before it reports a timeout.
const POLLS_BEFORE_TIMEOUT: usize = 1001;

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_wrong_chip_id_is_device_not_found() {
    let addr = 0x29;
    // A VL53L4ED answers 0xEBAA too, but any other id (here 0x0000) is not a VL53L4CD.
    // Nothing else is written: the ST driver stops before the boot wait.
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x01, 0x0F],
        vec![0x00, 0x00],
    )];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    let result = distance.init(&mut NoDelay).await;

    assert!(matches!(result, Err(Error::DeviceNotFound)));
    distance.release().done();
}

modulino_test!(
    test_distance_init_wrong_chip_id_is_device_not_found,
    distance_init_wrong_chip_id_is_device_not_found
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_boot_timeout() {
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

    let result = distance.init(&mut NoDelay).await;

    assert!(matches!(result, Err(Error::Timeout)));
    distance.release().done();
}

modulino_test!(test_distance_init_boot_timeout, distance_init_boot_timeout);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_data_ready_timeout_stops_ranging() {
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
    // The stop follows reads, so it comes after a 300 us pause.
    expectations.push(I2cTransaction::write(addr, vec![0x00, 0x87, 0x00]));
    let mut distance = Distance::new(I2cMock::new(&expectations));

    let result = distance.init(&mut NoDelay).await;

    assert!(matches!(result, Err(Error::Timeout)));
    distance.release().done();
}

modulino_test!(
    test_distance_init_data_ready_timeout_stops_ranging,
    distance_init_data_ready_timeout_stops_ranging
);

/// Oscillator frequency register (`0x0006`) value used by the timing tests: 48250 = 0xBC7A.
const OSC_FREQ: [u8; 2] = [0xBC, 0x7A];

/// Bus traffic of `set_range_timing(budget, 0)` (continuous mode) at `OSC_FREQ`.
///
/// Expected values come from `uld_timing.py`, a line-by-line translation of
/// `VL53L4CD_SetRangeTiming` (STM32duino VL53L4CD `vl53l4cd_api.cpp`, commit `b6ed0e2`), checked
/// against the `vl53l4cd` 0.4.0 crate on 25 vectors including its doc test (197500 us at
/// 48250 gives `0x04FC` and `0x05A8`).
fn set_range_timing_continuous(addr: u8, inter: u32, a: u16, b: u16) -> Vec<I2cTransaction> {
    let mut write_inter = vec![0x00, 0x6C];
    write_inter.extend(inter.to_be_bytes());
    vec![
        I2cTransaction::write_read(addr, vec![0x00, 0x06], OSC_FREQ.to_vec()),
        // After a 300 us pause: a write right after a read is lost on rp235x-hal.
        I2cTransaction::write(addr, write_inter),
        I2cTransaction::write(addr, vec![0x00, 0x5E, (a >> 8) as u8, a as u8]),
        I2cTransaction::write(addr, vec![0x00, 0x61, (b >> 8) as u8, b as u8]),
    ]
}

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_range_timing_continuous_matches_st() {
    let addr = 0x29;
    // (budget ms, RANGE_CONFIG_A, RANGE_CONFIG_B) from the ST formula at 48250.
    for (budget, a, b) in [
        (10, 0x0098, 0x00CC),
        (20, 0x01B2, 0x01EE),
        (50, 0x02F2, 0x03A1),
        (100, 0x03F9, 0x04A6),
        (200, 0x04FC, 0x05A8),
    ] {
        let expectations = set_range_timing_continuous(addr, 0, a, b);
        let mut distance = Distance::new(I2cMock::new(&expectations));

        distance
            .set_range_timing(budget, 0, &mut NoDelay)
            .await
            .unwrap();

        distance.release().done();
    }
}

modulino_test!(
    test_distance_range_timing_continuous_matches_st,
    distance_range_timing_continuous_matches_st
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_range_timing_autonomous_matches_st() {
    let addr = 0x29;
    // (budget ms, inter-measurement ms, RESULT_OSC_CALIBRATE_VAL raw, INTERMEASUREMENT_MS, A, B).
    // The raw calibration value is masked with 0x3FF: 0xFDF4 reads as 500.
    for (budget, inter_ms, calib, inter, a, b) in [
        (20, 50, [0x01, 0xF4], 26374u32, 0x00A0u16, 0x00D5u16),
        (20, 50, [0xFD, 0xF4], 26374, 0x00A0, 0x00D5),
        (20, 100, [0x03, 0xFF], 107926, 0x00A0, 0x00D5),
        (50, 200, [0x01, 0x2C], 63299, 0x01E9, 0x029B),
    ] {
        let mut write_inter = vec![0x00, 0x6C];
        write_inter.extend(inter.to_be_bytes());
        let expectations = [
            I2cTransaction::write_read(addr, vec![0x00, 0x06], OSC_FREQ.to_vec()),
            I2cTransaction::write_read(addr, vec![0x00, 0xDE], calib.to_vec()),
            I2cTransaction::write(addr, write_inter),
            I2cTransaction::write(addr, vec![0x00, 0x5E, (a >> 8) as u8, a as u8]),
            I2cTransaction::write(addr, vec![0x00, 0x61, (b >> 8) as u8, b as u8]),
        ];
        let mut distance = Distance::new(I2cMock::new(&expectations));

        distance
            .set_range_timing(budget, inter_ms, &mut NoDelay)
            .await
            .unwrap();

        distance.release().done();
    }
}

modulino_test!(
    test_distance_range_timing_autonomous_matches_st,
    distance_range_timing_autonomous_matches_st
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_range_timing_rejects_invalid_arguments() {
    let addr = 0x29;
    // ST reads the oscillator first, then rejects: budget outside 10..=200 ms, or an
    // inter-measurement period that is not longer than the budget (0 means continuous).
    for (budget, inter) in [(9, 0), (201, 0), (20, 20), (20, 10)] {
        let expectations = [I2cTransaction::write_read(
            addr,
            vec![0x00, 0x06],
            OSC_FREQ.to_vec(),
        )];
        let mut distance = Distance::new(I2cMock::new(&expectations));

        let result = distance.set_range_timing(budget, inter, &mut NoDelay).await;

        assert!(
            matches!(result, Err(Error::InvalidParameter)),
            "budget {budget} inter {inter}"
        );
        distance.release().done();
    }
    // A zero oscillator frequency is invalid too.
    let expectations = [I2cTransaction::write_read(
        addr,
        vec![0x00, 0x06],
        vec![0, 0],
    )];
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let result = distance.set_range_timing(20, 0, &mut NoDelay).await;
    assert!(matches!(result, Err(Error::InvalidParameter)));
    distance.release().done();
}

modulino_test!(
    test_distance_range_timing_rejects_invalid_arguments,
    distance_range_timing_rejects_invalid_arguments
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_start_ranging_continuous_writes_0x21() {
    let addr = 0x29;
    // StartRanging reads INTERMEASUREMENT_MS: 0 means continuous, start byte 0x21.
    let expectations = [
        I2cTransaction::write_read(addr, vec![0x00, 0x6C], vec![0, 0, 0, 0]),
        // Written 3 times: a write right after a read is lost on rp235x-hal.
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x21]),
    ];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    distance.start_ranging(&mut NoDelay).await.unwrap();

    distance.release().done();
}

modulino_test!(
    test_distance_start_ranging_continuous_writes_0x21,
    distance_start_ranging_continuous_writes_0x21
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_start_ranging_autonomous_writes_0x40() {
    let addr = 0x29;
    let expectations = [
        I2cTransaction::write_read(addr, vec![0x00, 0x6C], vec![0x00, 0x00, 0x67, 0x06]),
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x40]),
    ];
    let mut distance = Distance::new(I2cMock::new(&expectations));

    distance.start_ranging(&mut NoDelay).await.unwrap();

    distance.release().done();
}

modulino_test!(
    test_distance_start_ranging_autonomous_writes_0x40,
    distance_start_ranging_autonomous_writes_0x40
);

// The gap tests below count the pauses before a write that follows a read (300 us each) with a
// recording delay; the transaction lists above already show that each write goes out once.

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_read_distance_pauses_before_the_interrupt_clear() {
    let addr = 0x29;
    let expectations = read_transactions(addr, 0x09, [0x10, 0x00], [0x01, 0xF4]);
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    distance.read_distance(&mut delay).await.unwrap();

    assert_eq!(delay.total_ns, GAP_NS);
    distance.release().done();
}

modulino_test!(
    test_distance_read_distance_pauses_before_the_interrupt_clear,
    distance_read_distance_pauses_before_the_interrupt_clear
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_clear_interrupt_pauses_once() {
    let addr = 0x29;
    let expectations = [I2cTransaction::write(addr, vec![0x00, 0x86, 0x01])];
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    distance.clear_interrupt(&mut delay).await.unwrap();

    assert_eq!(delay.total_ns, GAP_NS);
    distance.release().done();
}

modulino_test!(
    test_distance_clear_interrupt_pauses_once,
    distance_clear_interrupt_pauses_once
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_start_ranging_pauses_before_the_start_byte() {
    let addr = 0x29;
    let expectations = [
        I2cTransaction::write_read(addr, vec![0x00, 0x6C], vec![0, 0, 0, 0]),
        I2cTransaction::write(addr, vec![0x00, 0x87, 0x21]),
    ];
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    distance.start_ranging(&mut delay).await.unwrap();

    assert_eq!(delay.total_ns, GAP_NS);
    distance.release().done();
}

modulino_test!(
    test_distance_start_ranging_pauses_before_the_start_byte,
    distance_start_ranging_pauses_before_the_start_byte
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_set_range_timing_pauses_before_the_first_write() {
    let addr = 0x29;
    let expectations = set_range_timing_continuous(addr, 0, 0x01B2, 0x01EE);
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    distance.set_range_timing(20, 0, &mut delay).await.unwrap();

    assert_eq!(delay.total_ns, GAP_NS);
    distance.release().done();
}

modulino_test!(
    test_distance_set_range_timing_pauses_before_the_first_write,
    distance_set_range_timing_pauses_before_the_first_write
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_pauses_three_times_and_polls_nothing() {
    // Boots and has data ready at once: one pause before the configuration table, one before the
    // interrupt clear, one before the range timing. No 1 ms polling waits.
    let addr = 0x29;
    let expectations = init_transactions(addr);
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    distance.init(&mut delay).await.unwrap();

    assert_eq!(delay.total_ns, 3 * GAP_NS);
    distance.release().done();
}

modulino_test!(
    test_distance_init_pauses_three_times_and_polls_nothing,
    distance_init_pauses_three_times_and_polls_nothing
);

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn distance_init_data_ready_timeout_pauses_before_the_stop() {
    // 1000 polls wait 1 ms each, then one pause of 300 us before the stop write; the table pause
    // comes first.
    let addr = 0x29;
    let mut expectations = init_transactions(addr);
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
    expectations.push(I2cTransaction::write(addr, vec![0x00, 0x87, 0x00]));
    let mut distance = Distance::new(I2cMock::new(&expectations));
    let mut delay = RecordingDelay::default();

    let result = distance.init(&mut delay).await;

    assert!(matches!(result, Err(Error::Timeout)));
    assert_eq!(delay.total_ns, 2 * GAP_NS + 1000 * 1_000_000);
    distance.release().done();
}

modulino_test!(
    test_distance_init_data_ready_timeout_pauses_before_the_stop,
    distance_init_data_ready_timeout_pauses_before_the_stop
);
