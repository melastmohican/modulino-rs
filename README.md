# modulino

[![Crates.io](https://img.shields.io/crates/v/modulino.svg)](https://crates.io/crates/modulino)
[![Documentation](https://docs.rs/modulino/badge.svg)](https://docs.rs/modulino)
[![License](https://img.shields.io/crates/l/modulino.svg)](LICENSE-MIT)

A hardware-agnostic, `no_std` Rust driver for Arduino Modulino breakout boards.

![The Modulino boards this crate is tested on: Knob, Buttons, Buzzer, Vibro, Pixels, Movement, Distance, Light, LED Matrix, Joystick, Latch Relay, Hub, Motors and two Thermo boards](docs/images/modulinos.jpg)

## Overview

This crate provides drivers for the Arduino Modulino family of breakout boards, designed to work with any microcontroller that implements the `embedded-hal` 1.0 I2C traits.

## Supported Modules

| Module | Sensor/IC | Implementation | Default Address |
| :--- | :--- | :--- | :--- |
| `Buttons` | Custom MCU | **Internal** | 0x3E |
| `Buzzer` | Custom MCU | **Internal** | 0x1E |
| `Pixels` | APA102 | **Internal** | 0x36 |
| `Distance` | VL53L4CD (VL53L4ED not supported until a Modulino with that chip can be tested; `init` returns `DeviceNotFound` on it) | **Internal** | 0x29 |
| `Movement` | LSM6DSOX | **Internal** | 0x6A/0x6B |
| `Knob` | Custom MCU | **Internal** | 0x3A/0x3B |
| `Thermo` | HS3003 (before v0.5), GXHT30C / SHT3x (v0.5 and later) | **External** (`hs3003` for the HS3003, `gxht30c` for the SHT3x); auto-detected | 0x44 / 0x45 |
| `Joystick` | Custom MCU | **Internal** | 0x2C |
| `LatchRelay` | Custom MCU | **Internal** | 0x02 |
| `Vibro` | Custom MCU | **Internal** | 0x38 |
| `LedMatrix` | IS31FL3733 | **Internal** | 0x39 |
| `Pressure` | LPS22HB | **Internal (Experimental)** | 0x5C |
| `Light` | LTR-381RGB | **Internal** | 0x53 |
| `OptoRelay` | Custom MCU | **Internal (Experimental)** | 0x14 |
| `Hub` | TCA9548A | **Internal** | 0x70 |
| `Motors` | Coprocessor | **Internal** | 0x24 |

## Usage

Add this to your `Cargo.toml`:

```toml
[dependencies]
modulino = "0.5"
```

### Example: RGB LEDs

```rust
use modulino::{Pixels, Color};

// Create a Pixels instance with your I2C bus
let mut pixels = Pixels::new(i2c)?;

// Set the first LED to red at 50% brightness
pixels.set_color(0, Color::RED, 50)?;

// Set all LEDs to blue
pixels.set_all_color(Color::BLUE, 25)?;

// Apply the changes
pixels.show()?;
```

### Example: Buttons

```rust
use modulino::Buttons;

let mut buttons = Buttons::new(i2c)?;

loop {
    // Read button states
    let state = buttons.read()?;
    
    // Update LEDs to match button states
    buttons.led_a.set(state.a);
    buttons.led_b.set(state.b);
    buttons.led_c.set(state.c);
    buttons.update_leds()?;
}
```

### Example: Buzzer

```rust
use modulino::{Buzzer, Note};

let mut buzzer = Buzzer::new(i2c)?;

// Play a tone at 440 Hz for 500ms
buzzer.tone(440, 500)?;

// Play a musical note
buzzer.play_note(Note::C5, 1000)?;

// Stop the tone
buzzer.no_tone()?;
```

### Example: Temperature & Humidity

```rust
use modulino::Thermo;

// Finds the board by itself: HS3003 (before v0.5) at 0x44 or SHT3x (v0.5 and later) at 0x45
let mut thermo = Thermo::new(i2c)?;
println!("Thermo variant: {:?} at 0x{:02X}", thermo.variant(), thermo.address());

// Read temperature and humidity (requires a delay provider)
let measurement = thermo.read(&mut delay)?;
println!("Temperature: {:.1}°C", measurement.temperature);
println!("Humidity: {:.1}%", measurement.humidity);
```

### Example: Distance Sensor

```rust
use modulino::Distance;

let mut distance = Distance::new(i2c);
distance.init(&mut delay)?;

// Start continuous ranging
distance.start_ranging(&mut delay)?;

// Read distance in millimeters once a measurement is ready
if distance.data_ready()? {
    match distance.read_distance(&mut delay)? {
        Some(mm) => println!("Distance: {} mm", mm),
        None => println!("No valid range (out of range or covered)"),
    }
}
```

### Example: Rotary Encoder

```rust
use modulino::Knob;

let mut knob = Knob::new(i2c)?;

// Set a range for the encoder value
knob.set_range(-100, 100);

loop {
    if knob.update()? {
        println!("Value: {}, Pressed: {}", knob.value(), knob.pressed());
    }
}
```

### Example: Joystick

```rust
use modulino::Joystick;

let mut joystick = Joystick::new(i2c)?;

// Set custom deadzone
joystick.set_deadzone(15);

loop {
    joystick.update()?;
    
    let (x, y) = joystick.position();
    if joystick.button_pressed() {
        println!("Button pressed at ({}, {})", x, y);
    }
}
```

### Example: Vibration Motor

```rust
use modulino::{Vibro, PowerLevel};

let mut vibro = Vibro::new(i2c)?;

// Vibrate at medium power for 500ms
vibro.on(500, PowerLevel::Medium)?;

// Or use a custom power level (0-100)
vibro.on_with_power(1000, 60)?;
```

### Example: Relay Control

```rust
use modulino::LatchRelay;

let mut relay = LatchRelay::new(i2c)?;

// Turn on the relay
relay.on()?;

// Check state
if relay.is_on()? == Some(true) {
    println!("Relay is ON");
}

// Turn off
relay.off()?;
```

### Example: IMU (Accelerometer/Gyroscope)

```rust
use modulino::Movement;

let mut movement = Movement::new(i2c)?;

// Read acceleration (in g)
let accel = movement.acceleration()?;
println!("Accel: x={:.2}g, y={:.2}g, z={:.2}g", accel.x, accel.y, accel.z);

// Read angular velocity (in dps)
let gyro = movement.angular_velocity()?;
println!("Gyro: x={:.2}°/s, y={:.2}°/s, z={:.2}°/s", gyro.x, gyro.y, gyro.z);
```

### Example: LED Matrix

```rust
use modulino::LedMatrix;

let mut matrix = LedMatrix::new(i2c);
matrix.init(&mut delay)?;

// Set a pixel (x: 0-15, y: 0-5) to full brightness
matrix.set_pixel(0, 0, 255)?;

// Update the display
matrix.show()?;
```

### Example: Pressure & Temperature

```rust
use modulino::Pressure;

let mut pressure = Pressure::new(i2c);

// Read atmospheric pressure in kPa (as the Arduino library does)
let kpa = pressure.pressure()?;
println!("Pressure: {:.2} kPa", kpa);

// Or in hPa (millibar), for altitude and weather formulas
let hpa = pressure.pressure_hpa()?;
println!("Pressure: {:.1} hPa", hpa);

// Read ambient temperature
let temp = pressure.temperature()?;
println!("Temperature: {:.1}°C", temp);
```

### Example: Color & Light Sensor

```rust
use modulino::Light;

let mut light = Light::new(i2c);
light.init(&mut delay)?;

// Read all color channels and calculations
let measurement = light.read()?;
println!("Lux: {:.2}", measurement.lux);
println!("Color: {}", measurement.color_name()); // e.g. "VIVID RED"

// Access the RGB and IR channels (raw ADC counts: 0..65534 at the default 16-bit
// resolution, not Arduino's 0..255)
println!("Red: {}, Green: {}, Blue: {}, IR: {}", 
    measurement.red, measurement.green, measurement.blue, measurement.ir);
```

### Example: Opto Relay Control

```rust
use modulino::OptoRelay;

let mut relay = OptoRelay::new(i2c)?;

// Turn on the opto relay
relay.on()?;

// Toggle state
relay.toggle()?;

// Turn off
relay.off()?;
```

### Example: Motors Control

```rust
use modulino::{Motors, DecayMode};

let mut motors = Motors::new(i2c)?;

// Configure steps per shaft revolution (e.g. 200)
motors.set_steps_per_revolution(200)?;

// Set DC speeds as percentage of full scale (0..100)
motors.set_speed_a(50)?;
motors.set_speed_b(75)?;

// Switch mode to stepper and command 200 steps at 60 RPM
motors.set_stepper_mode_enabled(true)?;
motors.move_stepper_rpm(200, 60.0, 0)?;
```

### Example: I2C Hub (Multiplexer)

```rust
use modulino::Hub;

let mut hub = Hub::new(i2c);

// Select port 2 (enables I2C channel 2)
hub.select(2)?;

// Now you can communicate with a Modulino device on channel 2
// ...

// Clear selection (disables all ports)
hub.clear()?;
```

## Cargo features

| Feature | Default | Description |
| :--- | :---: | :--- |
| `blocking` | yes | The plain `embedded-hal` 1.0 API used in every example above. Disabling it (`default-features = false`) switches every driver to its `embedded-hal-async` counterpart: same types, same method names, same `Result`s, just `.await`ed. |
| `defmt` | no | Derives `defmt::Format` on the error types, for logging on embedded targets. |

`blocking` and async are mutually exclusive, not additive: a bus is one or the other. If both end
up enabled in one build (another crate in the dependency tree turns `blocking` back on), blocking
wins. docs.rs shows the blocking API only.

```toml
# Blocking (default)
modulino = "0.5"

# Async
modulino = { version = "0.5", default-features = false }

# Either, with defmt logging
modulino = { version = "0.5", features = ["defmt"] }
```

## Async

With `default-features = false` every driver uses `embedded-hal-async`. The method names do not
change; the methods that use the bus become `async fn`, and the constructors that talk to the bus
(`Knob::new`, `Buttons::new`, `Thermo::new` and others) too. Constructors that only build the
driver (`Distance::new`, `Light::new`, `LedMatrix::new`, `Pressure::new`, `Hub::new`) stay plain.
Methods that take a delay take an `embedded_hal_async::delay::DelayNs`, for example
`embassy_time::Delay`.

```rust
use embassy_rp::i2c::{Config, I2c};
use modulino::{Knob, Thermo};

// Modulinos run at 100 kHz.
let mut config = Config::default();
config.frequency = 100_000;
let i2c = I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, config);

let mut knob = Knob::new(i2c).await?;
if knob.update().await? {
    defmt::info!("value {}", knob.value());
}
```

```rust
let mut thermo = Thermo::new(i2c).await?;
let m = thermo.read(&mut embassy_time::Delay).await?;
```

The async mode was run on a Raspberry Pi Pico 2 with `embassy-rp` 0.10 (December 2026): Knob,
Buttons, Thermo (HS3003 and SHT3x), Movement, Distance, Light, LedMatrix, Pixels, Buzzer, Vibro,
Joystick, LatchRelay, Hub and Motors (bus only, the motors had no power). Pressure and OptoRelay
have no board to test. The blocking mode was run on the same board with `rp235x-hal`.

Your own crate can follow the feature:

```toml
[dependencies]
modulino = { version = "0.5", default-features = false }
embedded-hal-async = "1.0"

[features]
default = ["blocking"]
blocking = ["modulino/blocking"]   # the name must be `blocking`
```

## Hardware Requirements

All Modulino devices communicate over I2C at 100kHz. They use the Qwiic/STEMMA QT connector standard for easy daisy-chaining.

## Custom I2C Addresses

Some modules can have their address changed. You can specify a custom address when creating a driver:

```rust
use modulino::{Buttons, addresses};

// Use default address
let buttons = Buttons::new(i2c)?;

// Use custom address
let buttons = Buttons::new_with_address(i2c, 0x40)?;
```

## Minimum Supported Rust Version (MSRV)

This crate requires Rust 1.85 or later (edition 2024).

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.

## Acknowledgments

This library is inspired by the [Arduino Modulino MicroPython library](https://github.com/arduino/arduino-modulino-mpy)
and [Arduino Modulino C++ library](https://github.com/arduino-libraries/Arduino_Modulino)
