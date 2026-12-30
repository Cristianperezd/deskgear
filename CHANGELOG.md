# Changelog

All notable changes to this project are documented here.
Versions follow [Semantic Versioning](https://semver.org/) and the format is based on
[Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

### Added
- **Battery notifications** menu: choose the low battery warning level (off, 10, 15, 20 or 30%;
  15% by default). The choice is kept in `settings.txt`.
- Optional **Mouse charged** notification when the mouse reports 100% after charging, off by
  default. The headset has none, because its percentage is too high while plugged in and it
  doesn't report when it is full.

### Changed
- The low battery warning is shown once per discharge, also across restarts and short stays on
  the charger. What was already shown is kept in `notified.txt` next to the exe. After
  unplugging the headset it waits until the value has settled.
- While the microphone is idle, deskgear checks for active sessions once a second and
  skips the ten peak and mute checks per second used during calls.

### Fixed
- Rescanning the same microphone during a call no longer restarts the 800 ms silence
  timer and delays the hardware mute indicator.
- Notifications are shown one after another, so a battery notification no longer replaces an
  update notification that is still on screen, or the other way round.
- Clicking a battery notification no longer opens the update dialog when an update is available.

## [0.1.3] - 2026-12-21

### Fixed
- The headset's battery no longer disappears until a restart after the PC wakes from sleep.
  The receiver's old handle could stay open without ever answering again, so deskgear now
  reopens the receivers on resume, and the headset's receiver whenever it stops answering.
- README: current size and memory use.

## [0.1.2] - 2026-12-11

### Added
- Update notifications: once a day deskgear checks GitHub for a newer release and shows a
  notification. Click it, or **Update to x.y.z** in the menu, to update: the new exe is
  downloaded, checked against the release's `SHA256SUMS.txt`, swapped in and restarted.
  Settings, autostart and learned battery rates are kept.
- Menu items **What's new**, **Check for updates now** and **Check for updates daily** (on by
  default; the choice is kept in `settings.txt` next to the exe).

Only GitHub is contacted, and nothing about you or your devices is sent.

## [0.1.1] - 2026-12-11

### Added
- Releases include a ready-to-run `deskgear-battery.exe`, `THIRD_PARTY_LICENSES.txt` and
  `SHA256SUMS.txt`, built by GitHub Actions when a version is tagged. Rust is no longer needed
  to install.
- `install.ps1 -FromRelease` downloads the exe from the latest release and checks its checksum;
  without Rust installed the script does this automatically.

### Fixed
- The microphone monitor no longer retries in a tight loop when the endpoint fails, and no
  longer keeps showing the last mute state after the microphone is unplugged.

### Removed
- `install.ps1` no longer removes the early prototypes (`GearBattery`, `HeadsetBattery`),
  names that other software could use.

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

[Unreleased]: https://github.com/Cristianperezd/deskgear/compare/v0.1.3...HEAD
[0.1.3]: https://github.com/Cristianperezd/deskgear/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/Cristianperezd/deskgear/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/Cristianperezd/deskgear/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Cristianperezd/deskgear/releases/tag/v0.1.0
