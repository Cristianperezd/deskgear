# Changelog

All notable changes to this project are documented here.
Versions follow [Semantic Versioning](https://semver.org/) and the format is based on
[Keep a Changelog](https://keepachangelog.com/).

## [0.1.0] - 2026-12-11

First public version.

### Added
- `deskgear-battery`, a Windows tray app with one icon per device: headset and mouse battery
  (percentage plus level bar, charging, low-battery notification, light and dark taskbar).
- Honest headset numbers: a charging glyph instead of the inflated figure while plugged in, a
  "settling" state after unplugging, and small voltage upticks ignored while discharging.
- Time left from the rated battery life, replaced by the rate learned from your own usage.
- Microphone mute indicator that detects the headset's hardware mute button from the endpoint's
  peak meter, without opening the microphone.
- Battery of connected Bluetooth devices that report it to Windows.
- `logitech-centurion` crate: PRO X 2 LIGHTSPEED battery and charging over HID.
- `mchose-hid` crate: MCHOSE wireless mouse battery and charging through the 2.4 GHz receiver.
- `install.ps1` to build, install, start with Windows and pin the icons, or uninstall.
- `docs/PROTOCOLS.md` with the byte-level protocols and hardware captures.
- CI on Windows: build, tests and clippy.

[0.1.0]: https://github.com/Cristianperezd/deskgear/releases/tag/v0.1.0
