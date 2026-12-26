mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::Buttons;

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn buttons_and_leds() {
    let addr = 0x3E;
    let expectations = [
        I2cTransaction::read(addr, vec![0x7C, 0x00, 0x01, 0x00]),
        I2cTransaction::write(addr, vec![0x00, 0x01, 0x00]),
    ];
    let mut buttons = Buttons::new(I2cMock::new(&expectations)).await.unwrap();
    assert!(buttons.button_b_pressed());
    buttons.set_leds(false, true, false).await.unwrap();
    buttons.release().done();
}

modulino_test!(test_buttons_and_leds, buttons_and_leds);
