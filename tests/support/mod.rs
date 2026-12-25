//! Shared dual-mode test harness. Each test body is written once, async-first, annotated with
//! `#[maybe_async_cfg::maybe(...)]`, and `modulino_test!` runs it under both `cargo test`
//! (blocking) and `cargo test --no-default-features` (async, driven by `pollster`).
#![allow(dead_code)]

/// Registers `#[test] fn $name` that calls the body function `$body` directly (blocking)
/// or through `pollster::block_on` (async).
#[macro_export]
macro_rules! modulino_test {
    ($name:ident, $body:ident) => {
        #[test]
        fn $name() {
            #[cfg(feature = "blocking")]
            {
                $body();
            }
            #[cfg(not(feature = "blocking"))]
            {
                pollster::block_on($body());
            }
        }
    };
}
