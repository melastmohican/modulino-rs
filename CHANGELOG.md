# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.1] - 2026-12-26

### Fixed
- `Movement::new` failed with `Error::DataError` on a freshly powered board on `rp235x-hal` (also in 0.4.0 and 0.5.0). Every configuration write followed a read, and a write that starts less than about 100 us after a read is dropped without an error at 100 kHz, so the retries failed the same way. `init` now writes each register twice back to back and then reads all four back, rewriting any that did not stick. Bench, 26 Dec 2026, registers cleared first: the old sequence landed all four registers in 0 of 30 runs, writing each twice in 30 of 30. No API change.

## [0.5.0] - 2026-12-26

### Breaking changes
- New default-on `blocking` feature. With it (the default) the API is the same as before. With `default-features = false` the drivers switch to `embedded-hal-async`: the same types and method names, but methods that use the bus are `async fn` (`new` too, where it talks to the bus), so a consumer that disables default features gets a different API. The two modes are mutually exclusive (with both, blocking wins), and docs.rs shows only the blocking API. Every driver works in both modes (`Buttons`, `Buzzer`, `Distance`, `Hub`, `Joystick`, `Knob`, `LatchRelay`, `LedMatrix`, `Light`, `Motors`, `Movement`, `OptoRelay`, `Pixels`, `Pressure`, `Thermo`, `Vibro` and `I2cDevice`). Minimum Rust version stays 1.85 in both modes.
- `Distance::set_range_timing`, `start_ranging`, `clear_interrupt` and `read_distance`, and now also `Light::init` and `Pressure::init`, take a `delay: &mut impl DelayNs` argument (`set_range_timing(budget, inter, delay)`, `Light::init(delay)`), and `Distance::init` uses the delay it already takes. Each waits 300 us before a write that follows a read, which replaces repeating the write three times. On a Raspberry Pi Pico 2 (`rp235x-hal`, 100 kHz) a write that starts less than about 100 us after a read is lost without an error (bench, 22 Dec 2026: one write after a 300 us pause landed 40 of 40, three back-to-back writes landed 39 of 40), so the repeat was a heuristic that depended on the bus speed. Checked on a Raspberry Pi Pico 2 with the pause: `data_ready()` was still true after `read_distance` in 0 of 200 tries (200 of 200 before), and 105 bytes of configuration and range registers read back identical to Arduino_Modulino's.
- `LedMatrix::init` and `LedMatrix::set_mode` take a `delay: &mut impl DelayNs` argument and wait 5 ms after the mode write before they return. On a Raspberry Pi Pico 2 (`rp235x-hal`) a frame sent 1 ms after the mode write froze the module and the whole I2C bus until the module was power cycled; pauses of 2 ms or more were safe (bench, 24 Dec 2026). Arduino_Modulino waits 1 ms, which its slower `Wire` makes enough. Checked on a Raspberry Pi Pico 2 with the matrix alone: 20 rounds of grayscale and monochrome pictures, each sent right after `set_mode` returned, gave 0 bus errors and no freeze.
- `Distance::set_timing_budget` and `Distance::set_inter_measurement` are replaced by `Distance::set_range_timing(timing_budget_ms, inter_measurement_ms)`, a port of ST's `VL53L4CD_SetRangeTiming`. It reads the oscillator frequency from the sensor and computes the range configuration as ST does, instead of using fixed constants (the old inter-measurement value was a `64 * ms` approximation). The budget must be 10 to 200 ms (before, any value was accepted and unknown ones fell back to 20 ms), and an inter-measurement period must be 0 (continuous) or longer than the budget; otherwise it returns `Error::InvalidParameter`.
- `Distance::init` now leaves the sensor at a 20 ms budget in continuous mode, as Arduino_Modulino does (`setRangeTiming(20, 0)`). It used to use autonomous mode with a 50 ms period. Readings arrive faster. `Distance::start_ranging` writes `0x21` in continuous mode and `0x40` otherwise, as ST's `VL53L4CD_StartRanging` does (it always wrote `0x40`), and does not wait for the first measurement. Checked on a Raspberry Pi Pico 2: `0x006C` reads 0, ranging runs and 100-sample batches show a spread of about 20 mm. On a Raspberry Pi Pico 2 a write that follows a read within about 100 us is lost (the HAL does not report it); see the breaking change on the delay argument below.

### Added
- Async mode: build with `default-features = false` to use `embedded-hal-async` for every driver (see the `blocking` entry under "Breaking changes"). README has a "Cargo features" table and an "Async" section, and the crate documentation a "Cargo features" section. Run on a Raspberry Pi Pico 2 with `embassy-rp` 0.10: Knob, Buttons, Thermo (HS3003 and SHT3x), Movement, Distance, Light, LedMatrix, Pixels, Buzzer, Vibro, Joystick, LatchRelay, Hub and Motors (bus only).

### Fixed
- `Vibro::off()` (and `stop()`, and the `off()` inside `Vibro::new`) did not stop the motor: it sent 8 zero bytes, as Arduino's `ModulinoVibro::off()` does, and the module ignores that frame. A motor started with `on_continuous` kept running for about 65 seconds (checked on the bench with the Arduino library as well). It now sends the 12-byte frame with duration 0 and power 0, which stops the motor at once.
- `Pressure::init` waits 300 us before the `CTRL_REG1` write, because the write follows a `write_read` and that pattern lost a write that came too soon on the Raspberry Pi Pico 2 for Distance and Light. EXPERIMENTAL: no Modulino Pressure board exists, so this is not tested on hardware. The other drivers were checked on the Pico 2 (Knob, LatchRelay, LED matrix, Motors: 40 of 40 writes landed after a read) and need no change.
- `Light::init` now sets the sensor up on the Raspberry Pi Pico 2 (`rp235x-hal`, 100 kHz). Its first write, the gain, followed the status read and was lost without an error, so gain and rate stayed at the chip defaults (3x, 18 bit, 100 ms) while `lux` assumed 18x and 16 bit. The gain write now waits 300 us after the status read (it was first repeated three times). Checked on a Raspberry Pi Pico 2 with the pause: `0x04 = 0x40` and `0x05 = 0x04` read back, like Arduino_Modulino's.
- `Distance::clear_interrupt` (and so `read_distance`) never cleared the interrupt on a Raspberry Pi Pico 2: the write followed reads and was lost, so `data_ready()` stayed true and the same measurement was read again and again (200 of 200 checks). It now clears (0 of 200), and `data_ready()` is false until the sensor has a new measurement. The configuration `init` writes now matches Arduino_Modulino register for register: 97 registers read back on the same board are identical (before, register `0x2D` read `0x00` instead of ST's `0x12`).
- `discover()` on all 13 modules (Buttons, Buzzer, Distance, Joystick, Knob, LatchRelay, LedMatrix, Light, Motors, Movement, OptoRelay, Pixels, Pressure, Vibro) probed with a zero-length write, which `rp235x-hal` rejects with `InvalidWriteBufferLength` before anything reaches the bus. They now probe with a 1-byte read. Run on a Raspberry Pi Pico 2, it finds Buttons, Buzzer, Distance, Joystick, Knob, LatchRelay, LedMatrix, Light, Movement, Pixels, Vibro, Motors and Thermo (HS3003 at 0x44, SHT3x at 0x45). OptoRelay and Pressure keep their experimental warning (no board exists to buy).

### Changed
- `Thermo` uses `hs3003` 0.3.0 (was 0.1.1) for the HS3003 and the new `gxht30c` 0.1.0 crate for the SHT3x, both maintained alongside this crate, instead of its own SHT3x code. Behaviour and bus transactions are unchanged (the 15 tests with bytes from real boards pass in both modes). `ThermoMeasurement` converts from both crates' measurements, and `Hs3003Error` is still re-exported. `hs3003` 0.3.0 needs Rust 1.85 and edition 2024, as this crate does.
- `Thermo::read` documents that the SHT3x is read with command `0x2400` (high repeatability, 15 ms, both CRCs checked), while Arduino_Modulino takes the fast `0x2416` read (4 ms, no CRC check). `gxht30c` offers that read as `read_fast`.
- `Distance::init` now fails the way the ST driver does. It returns `Error::DeviceNotFound` when the model id (`0x010F`) is not `0xEBAA`, and `Error::Timeout` when the sensor does not boot, or has no data ready after the first measurement, within 1001 polls of 1 ms (it used to carry on silently and report `Ok`). After a data-ready timeout it stops ranging first. A VL53L4ED has the same model id, so this does not tell the two chips apart.
- `Distance::init` now loads the configuration table of ST's VL53L4CD ULD driver, the one Arduino_Modulino uses, instead of the table of ST's ultra-low-power driver. The sigma threshold is 90 mm (was 45 mm) and the minimum signal rate 1.0 MCPS (was about 1.46 MCPS), so `read_distance` returns `Some` for more readings at long range and on dark targets. `init` no longer writes `0x0081` and `0x004B` after the table. Not yet checked on the bench against the old table.
- `Light::lux` and `Light::read` now compute the IR correction like Arduino_LTR381RGB: the ratio `ir / green` is an integer division, so the correction only applies when IR is at least the green count. For normal light the lux value is up to about 3% higher than before and equals Arduino's before its truncation to an integer (we keep the fraction). Checked against the C++ source, not on the bench.
- New `Error::DeviceReset`, returned by `Light::read` and `Light::lux` when `MAIN_STATUS` bit 5 reports a power-on event (the sensor was reset, for example by a brown-out, and is back at its default gain, rate and `MAIN_CTRL`). Call `Light::init` again. Arduino_LTR381RGB resets and re-runs `begin()` on its own at that point; we return the error instead because `init` needs the caller's choice of configuration. Code that matches `Error` exhaustively needs a new arm. Mock-tested only.
- `Light::read` and `Light::lux` now wait for new data (`MAIN_STATUS` bit 3, at most 5000 polls, then `Error::Timeout`) and read IR, green, red and blue in one 12-byte transaction, like Arduino_Modulino. Before, four separate reads could mix channels from different conversions, and a read right after `init` could return zeros (bench: red 537, green 0, blue 182, lux 0). `Light::lux` used to read IR and green separately. `ir()` and `raw_lux()` are unchanged.
- Docs: `Distance::init` and the `Distance` module docs no longer say a VL53L4ED reports the same model id as the VL53L4CD. It reports `0xECAA`, so a board with that chip makes `init` return `DeviceNotFound`; Arduino_Modulino falls back to a VL53L4ED driver there; this crate has none and will not until a Modulino with that chip is available to test. The README table says the same.
- Docs: `LightMeasurement` states that red, green, blue and IR are raw ADC counts (0 to 65534 at 16 bit), not Arduino's 0 to 255, and `color_name` states that it assumes 16-bit resolution. The README example says the same. The `MAIN_CTRL` comment in `Light::enable` now reads "colour-sensor (RGB) mode".
- Docs: `LatchRelay::on` and `off` now say to leave about 500 ms between commands (the firmware drops commands sent within about 100 ms), and `LedMatrix::set_mode` warns against repeating its write.
- `Motors` is no longer marked experimental. The maintainer ran a Rust port of the Arduino Motors examples (basic DC, PWM frequency, stepper by RPM, telemetry) on a Raspberry Pi Pico 2 after running the Arduino originals on the same module.

## [0.4.0] - 2026-12-20

Parity with Arduino_Modulino 0.10.0 (reference commit `24d08a9`) and its sensor libraries.
Checked against the C++ source, then on a Raspberry Pi Pico 2 (`rp235x-hal`) for Movement, Distance and Thermo (a v0.3 and a v0.5 board). Pressure and Light were not tested on hardware.

### Breaking changes
- `Pressure::pressure()` now returns **kPa**, as the Arduino library does, instead of hPa. Use `pressure_hpa()`, or `pressure() * 10.0`, to keep the old value.
- `Thermo::new` now returns `Result` (`DeviceNotFound` if no board answers), because it must find the board. `Thermo::release()` now returns the I2C bus and `Thermo::inner()` is removed.
- `Movement` is configured as in Arduino_LSM6DSOX: accelerometer +-4 g (was +-2 g), gyroscope 2000 dps (was 250 dps), 104 Hz. Values are scaled to match. No soft reset is sent at init and WHO_AM_I `0x69` is accepted next to `0x6C`.
- `Movement::data_ready()` is true only when both the accelerometer and the gyroscope have a new sample (it was true for either).
- `Distance::read_distance()` returns `None` when the range is invalid: the raw status is not 9 or no SPAD was used. Before, such readings came back as a distance.
- `Light` colour names use the Arduino saturation cutoffs: above 80 is `VERY VIVID`, above 60 is `VIVID` (they were 95 and 80).
- The minimum supported Rust version is now **1.85** (was 1.75) and the crate uses **edition 2024**. Build with Rust 1.85 or newer.

### Added
- **Modulino Thermo v0.5** (GXHT30C, SHT3x protocol, `0x45`). `Thermo::new` detects the board, `Thermo::new_with_address`, `variant()` (`ThermoVariant::Hs3003` or `Sht3x`) and `address()` are new, and `addresses::THERMO_V2` is `0x45`. Readings are CRC-checked and a bad CRC returns `Error::DataError`. Selecting `0x44` on a v0.5 board needs solder jumper SJ1; that case is covered by mock tests only.
- `Pressure::pressure_hpa()`.
- `release.yml`: tagged releases publish to crates.io through Trusted Publishing.

### Fixed
- `Movement::new` reads each configuration register back and rewrites it up to three times. On `rp235x-hal` the first write after the `WHO_AM_I` read was dropped, which left the gyroscope switched off (it read exactly 0 dps). `Error::DataError` is returned if a register never takes its value.
- `Thermo` detection no longer sends empty writes, which `rp235x-hal` rejects, and uses one write-then-read for the SHT3x status command, because an SHT3x NACKs reads for about 1 ms after a command.

### Notes
- `Pressure` is untested on hardware (no board available). For `Light`, init and reads work on a Pico 2, but the saturation names (`VIVID`, `VERY VIVID`) were not reached with a saturated red source. For `Distance`, valid and `None` readings were checked, but not against a ruler.
- `discover` on `Movement`, `Distance`, `Pressure` and `Light` still probes with an empty write, which `rp235x-hal` rejects; construct those drivers with `new` instead. `Thermo::discover` uses the new detection and is not affected.

## [0.3.0] - 2026-07-02

### Added
- Native driver for **Modulino Motors** (`Motors`, `DecayMode`) at `0x24`: DC speed as percent or raw, per-channel invert, stepper moves by steps and by RPM, decay mode, PWM frequency, half-full-scale and half-step modes, current sensing, and `release_coils` / `hold_coils` (experimental).
- `addresses::HUB`, `addresses::MOTORS` and `pinstrap::MOTORS` constants.

### Changed
- `Hub` is no longer marked experimental; its docs now link the official Arduino hardware documentation, and `DEFAULT_ADDRESS` reuses `addresses::HUB`.

### Fixed
- `Joystick` axis signs now match the Arduino library: `x` and `y` are computed as `128 - raw` instead of `raw - 128`, so the sign of both axes flips.

## [0.2.0] - 2026-05-24

### Added
- Native, optimized internal driver for **Modulino LED Matrix** (`LedMatrix`).
- Native internal driver for **Modulino Light** (`Light`) sensor with 1:1 parity with Arduino C++ implementation.
- Native internal driver for **Modulino Pressure** (`Pressure`) sensor (untested/experimental).
- Native internal driver for **Modulino Opto Relay** (`OptoRelay`) module (untested/experimental).
- Native internal driver for **Modulino Hub** (`Hub` / I2C multiplexer) for TCA9548A (untested/experimental).
- Examples and extensive unit/mock tests for the new drivers.

### Fixed
- Fixed redundant display buffer zeroing loops in the LED Matrix driver to optimize rendering performance.
- Resolved various Clippy lint warnings to improve code cleanliness.
- Modernized Continuous Integration (CI) workflows to use Node 24 and eliminate deprecation warnings.

## [0.1.0] - 2026-02-01

### Added

- Initial release
- Support for Modulino Buttons (three buttons with LEDs)
- Support for Modulino Buzzer (piezo speaker with musical notes)
- Support for Modulino Pixels (8 RGB LEDs)
- Support for Modulino Distance (VL53L4CD ToF sensor)
- Support for Modulino Movement (LSM6DSOX IMU)
- Support for Modulino Knob (rotary encoder with button)
- Support for Modulino Thermo (wraps `hs3003` crate for HS3003 sensor)
- Support for Modulino Joystick (analog joystick with button)
- Support for Modulino Latch Relay (latching relay)
- Support for Modulino Vibro (vibration motor)
- `defmt` feature for embedded debugging support
- Comprehensive documentation and examples

[Unreleased]: https://github.com/melastmohican/modulino-rs/compare/v0.5.1...HEAD
[0.5.1]: https://github.com/melastmohican/modulino-rs/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/melastmohican/modulino-rs/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/melastmohican/modulino-rs/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/melastmohican/modulino-rs/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/melastmohican/modulino-rs/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/melastmohican/modulino-rs/releases/tag/v0.1.0
