mod support;

use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTransaction};
use modulino::Hub;

#[maybe_async_cfg::maybe(
    sync(feature = "blocking", keep_self),
    async(not(feature = "blocking"), keep_self)
)]
async fn hub_select_and_clear() {
    let addr = 0x70; // Default TCA9548A multiplexer address

    let expectations = [
        // 1. select(port 0) -> writes 1 << 0 = 0x01
        I2cTransaction::write(addr, vec![0x01]),
        // 2. select(port 5) -> writes 1 << 5 = 0x20
        I2cTransaction::write(addr, vec![0x20]),
        // 3. clear() -> writes 0x00
        I2cTransaction::write(addr, vec![0x00]),
    ];

    let i2c = I2cMock::new(&expectations);
    let mut hub = Hub::new(i2c);

    hub.select(0).await.unwrap();
    hub.select(5).await.unwrap();
    hub.clear().await.unwrap();

    hub.release().done();
}

modulino_test!(test_hub_select_and_clear, hub_select_and_clear);
