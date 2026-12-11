# mchose-hid

Reads the battery level and charging state of **MCHOSE** wireless mice through their 2.4 GHz receiver over HID. It only reads and never changes mouse settings.

Tested: **K7 Ultra** (receiver `5253:1020`), including charging on the MagDock.

```rust
let api = hidapi::HidApi::new()?;
if let Some(rx) = mchose_hid::Receiver::open(&api) {
    match rx.query_battery()? {
        Some(b) => println!("{}: {}% charging={}", rx.name(), b.percent, b.charging),
        None => println!("no answer (mouse idle), try again"),
    }
}
```

An idle mouse rarely answers, because a 2.4 GHz mouse only talks to its receiver while it moves. Keep the last value and retry; querying right after the cursor moves works best.

The protocol is described in [`docs/PROTOCOLS.md`](../../docs/PROTOCOLS.md). It's based on [icepie/mchose-linux](https://github.com/icepie/mchose-linux) and [LORQAQ/mchose-tray](https://github.com/LORQAQ/mchose-tray) and verified on hardware; this is an independent implementation.

License: MIT
