# logitech-centurion

Reads the battery level and charging state of Logitech **Centurion** headsets directly from the USB receiver over HID. G HUB is not needed.

Supported: **PRO X 2 LIGHTSPEED** (receiver `046D:0AF7`).

```rust
let api = hidapi::HidApi::new()?;
if let Some(headset) = logitech_centurion::Headset::open(&api) {
    headset.request_battery()?;
    while let Some(event) = headset.read_event(1000)? {
        if let logitech_centurion::Event::Battery(b) = event {
            println!("{}: {}% charging={}", headset.name(), b.percent, b.charging);
            break;
        }
    }
}
```

The percentage is the headset's own voltage-based estimate, and it reads high while charging.

The protocol is described in [`docs/PROTOCOLS.md`](../../docs/PROTOCOLS.md). It's based on [HeadsetControl](https://github.com/Sapd/HeadsetControl) and verified on hardware; this is an independent implementation.

License: MIT
