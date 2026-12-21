# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed
- `Thermo` detection of a v0.5 board (SHT3x): the status command and its reply are now one write-then-read (repeated start). An SHT3x NACKs reads for about 1 ms after a command, so a separate write followed by a read failed and `Thermo::new` returned `DeviceNotFound` on a V2-only bus. This also lets `rp235x-hal` report a missing device, which its short writes do not. Found on hardware.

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

[Unreleased]: https://github.com/melastmohican/modulino-rs/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/melastmohican/modulino-rs/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/melastmohican/modulino-rs/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/melastmohican/modulino-rs/releases/tag/v0.1.0
