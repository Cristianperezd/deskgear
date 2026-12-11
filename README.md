# deskgear

Open-source tools for desk peripherals (headsets, mice, …) that talk to the devices directly over HID, without needing each vendor's companion app.

| Part | What it is |
|---|---|
| [`apps/battery-tray`](apps/battery-tray) | **deskgear-battery**: headset and mouse battery levels in the Windows 11 taskbar |
| [`crates/logitech-centurion`](crates/logitech-centurion) | Rust library: battery and charging state of Logitech Centurion headsets (PRO X 2 LIGHTSPEED) |
| [`crates/mchose-hid`](crates/mchose-hid) | Rust library: battery and charging state of MCHOSE wireless mice |

The libraries are independent. You can use one without the other or without the app. Protocol details and their sources are in [`docs/PROTOCOLS.md`](docs/PROTOCOLS.md).

## deskgear-battery

A tiny native tray app (~400 KB, ~3 MB of memory) that shows a live battery percentage for each connected device:

- **Headset icon:** the percentage with a level bar underneath.
- **Mouse icon:** the percentage with a level bar on the right side.
- **Bar colors:** green above 50%, amber from 16–50%, red at 15% or below, blue while charging.
- **Grey number:** the device hasn't answered for a long time, so this is the last known reading.
- **Hover** for details, **left-click** to refresh, **right-click** for the menu (refresh, start with Windows, exit).
- **Low battery:** a notification shows once when a device drops to 15%.
- **Only connected devices get an icon.** If you only have one supported device, you only see that one.

Battery reads are read-only. The app never changes device settings.

### Supported devices

| Device | Notes |
|---|---|
| Logitech **PRO X 2 LIGHTSPEED** (receiver `046D:0AF7`) | G HUB not needed. While charging, the headset's own percentage reads high; it settles a few minutes after unplugging. |
| **MCHOSE** wireless mice on the 2.4 GHz receiver (tested: K7 Ultra on `5253:1020`) | Includes charging on the MagDock. An idle mouse rarely answers, so the app keeps the last value and re-reads when you move it. |
| Any **Bluetooth** headset that reports battery to Windows | Only devices that are currently connected are shown. |

### Install

Requires Windows 10/11 and a Rust toolchain (MSVC).

```powershell
git clone https://github.com/Cristianperezd/deskgear
cd deskgear
powershell -ExecutionPolicy Bypass -File install.ps1
```

This builds a release exe, copies it to `%LOCALAPPDATA%\deskgear`, enables start with Windows, launches it, and pins its icons to the visible part of the taskbar.

To uninstall, run `install.ps1 -Uninstall`.

If an icon still ends up under the `^` arrow, go to **Settings → Personalization → Taskbar → Other system tray icons** and turn on `deskgear-battery`.

### Diagnostics

- `deskgear-battery.exe --test C:\some\folder` writes `status.txt` (what was detected) and `icons.bmp` (an icon preview) to that folder.
- While running, the app logs mouse battery changes to `%LOCALAPPDATA%\deskgear\log.txt`.

## Credits

The protocols were reverse-engineered by others first. This project is an independent implementation: it uses the protocol facts (which bytes to send and where each value is), verified on real hardware, and contains no code from these projects.

- [Sapd/HeadsetControl](https://github.com/Sapd/HeadsetControl) (GPL-3.0): Logitech PRO X 2 LIGHTSPEED battery protocol.
- [icepie/mchose-linux](https://github.com/icepie/mchose-linux) (MIT): MCHOSE `0x11` feature-report protocol.
- [LORQAQ/mchose-tray](https://github.com/LORQAQ/mchose-tray) (MIT): MCHOSE model IDs and protocol notes.
- [QPRS-6/mchose_battery](https://github.com/QPRS-6/mchose_battery) (MIT): MCHOSE reply layout cross-check.

## License

MIT, see [LICENSE](LICENSE).
