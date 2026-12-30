<div align="center">

# deskgear

**Your headset and mouse battery, plus your mic's mute state, live in the Windows taskbar.**<br>
No G HUB, no vendor app. It talks to the devices directly.

<a href="https://github.com/Cristianperezd/deskgear/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Cristianperezd/deskgear?style=for-the-badge&color=21262d&label=release"></a>
<a href="https://github.com/Cristianperezd/deskgear/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/Cristianperezd/deskgear/ci.yml?branch=main&style=for-the-badge&label=CI"></a>
<a href="#install"><img alt="Windows 10 | 11" src="https://img.shields.io/badge/Windows_10_%7C_11-21262d?style=for-the-badge&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nIzRjYzJmZicgZD0nTTAgMGgxMS40djExLjRIMHpNMTIuNiAwSDI0djExLjRIMTIuNnpNMCAxMi42aDExLjRWMjRIMHpNMTIuNiAxMi42SDI0VjI0SDEyLjZ6Jy8+PC9zdmc+"></a>
<a href="#for-developers"><img alt="Rust" src="https://img.shields.io/badge/Rust-21262d?style=for-the-badge&logo=rust&logoColor=dea584"></a>
<a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/MIT_License-21262d?style=for-the-badge&logo=opensourceinitiative&logoColor=3fb950"></a>
<img alt="~600 KB, 5 MB RAM" src="https://img.shields.io/badge/~600_KB_·_5_MB_RAM-21262d?style=for-the-badge">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/taskbar-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/taskbar-light.png">
  <img alt="Headset and mouse battery icons in the Windows 11 taskbar, with a tooltip" src="docs/images/taskbar-dark.png" width="600">
</picture>

</div>

---

## Features

- 🎧 **Headset icon:** the percentage with a level bar underneath.
- 🖱️ **Mouse icon:** the percentage with a level bar on the right, so you can tell them apart at a glance.
- 🎙️ **Mic mute indicator:** a red icon while your headset mic is muted, including your headset's own mute button, which Windows normally can't see.
- 🔵 **Charging:** the bar turns blue, including on a charging dock. The headset shows ⚡ instead of a number, because its own figure is inflated while plugged in.
- 📉 **Honest numbers:** small voltage upticks are ignored, so the level only goes down while in use. After unplugging the headset, the number stays faded until it settles at its real value.
- ⏱️ **Time left from your usage:** the tooltip starts with the rated battery life, then learns how fast *your* battery actually drains.
- 🔔 **Battery notifications:** one when a device drops to 15% (or 10, 20, 30%, or off) and, if you turn it on, one when the mouse is charged.
- 🌗 **Follows your taskbar theme,** light or dark.
- 🪶 **Tiny:** one ~600 KB native exe using about 5 MB of private memory. No services, no runtime.
- 🔒 **Read-only:** it only reads battery data and never changes device settings.
- ⬆️ **Updates itself:** a notification when a new release is out, and one click to install it (checksum-verified). Only GitHub is contacted; the daily check can be turned off in the menu.
- 🧩 **Only what you have:** devices that aren't connected get no icon.

## What the icons mean

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/states-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/states-light.png">
  <img alt="Icon states for headset and mouse: full, good, medium, low, charging, settling, last reading, off" src="docs/images/states-dark.png">
</picture>

| Bar | Meaning |
|---|---|
| 🟩 Green | above 50% |
| 🟨 Amber | 16–50% |
| 🟥 Red | 15% or less (the number turns red too) |
| 🟦 Blue | charging (the headset shows ⚡ instead of a number) |
| faded number | headset just unplugged, the value is still settling |
| ⬜ Grey | no answer for a long time, so this is the last reading |
| `–` | device off, or no reading yet |

### Battery notifications

Right-click → **Battery notifications**:

- **Low battery:** off, 10%, 15% (default), 20% or 30%. You get one warning per discharge. It isn't repeated after a restart, sleep, a reconnection or a small voltage uptick; the level has to rise by more than 5 points first. The icon colours don't change with this setting.
- **Mouse charged** (off by default): one notification when the mouse reports 100% after charging. Not available for the headset, whose percentage is too high while plugged in and which doesn't report when it is full, nor for Bluetooth devices, because Windows only gives deskgear their percentage.

After unplugging the headset, a low battery warning waits until its value has settled.

### Mic mute indicator

| Icon | Meaning |
|---|---|
| 🎙️ plain mic | an app is using your mic and it's **live** |
| 🟥 red square with a slashed mic | **muted**, either with the headset's button or in Windows |
| no icon | no app is using the mic right now |

Most headsets mute in hardware and never tell the PC. deskgear notices because a muted mic sends *exact* digital silence, while a live one always carries a little background noise. It only reads the level meter Windows already computes and never opens the mic itself, so it doesn't trigger the "microphone in use" indicator. See [how it works](docs/PROTOCOLS.md#microphone-mute-detection).

**Hover** for details, **left-click** to refresh, **right-click** for the menu:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/menu-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/menu-light.png">
  <img alt="Right-click menu with device details, Refresh now, Start with Windows and Exit" src="docs/images/menu-dark.png" width="340">
</picture>

## Supported devices

| Device | Connection | Notes |
|---|---|---|
| Logitech **PRO X 2 LIGHTSPEED** | USB receiver `046D:0AF7` | Battery, charging, on/off. G HUB not needed. |
| **MCHOSE** wireless mice (tested: **K7 Ultra**) | 2.4 GHz receiver `5253:1020` | Battery and charging, including on the MagDock. |
| Any **Bluetooth** headset that reports battery to Windows | Bluetooth | Only devices that are currently connected are shown. |
| **Mic mute:** PRO X 2 LIGHTSPEED, otherwise your default communications mic | Windows audio | Tested on the PRO X 2. Works with any mic that sends digital silence when muted. Virtual mics (NVIDIA Broadcast, Voicemeeter…) are skipped because they gate silence to zero. |

Have another device? See [`docs/PROTOCOLS.md`](docs/PROTOCOLS.md) for how support is added. Issues and PRs with captures are welcome.

## Install

Requires Windows 10 or 11 (x64).

**Download:** get [`deskgear-battery.exe`](https://github.com/Cristianperezd/deskgear/releases/latest/download/deskgear-battery.exe) from the [latest release](https://github.com/Cristianperezd/deskgear/releases/latest), put it in a folder of its own (for example `%LOCALAPPDATA%\deskgear`) and run it. Turn on **Start with Windows** from its right-click menu. Its settings, log, learned battery rates and the notifications already shown are kept next to the exe.

> [!NOTE]
> The exe is not code-signed, so Windows SmartScreen may warn on first launch. Select **More info → Run anyway**. `SHA256SUMS.txt` in the release lets you check the download.

**Or with the install script**, which also pins the icons to the visible part of the taskbar:

```powershell
git clone https://github.com/Cristianperezd/deskgear
cd deskgear
powershell -ExecutionPolicy Bypass -File install.ps1
```

It installs to `%LOCALAPPDATA%\deskgear`, enables **start with Windows** and launches the app. If a [Rust toolchain](https://rustup.rs) (MSVC) is installed it builds from source; otherwise, or with `-FromRelease`, it downloads the exe from the latest release and checks its checksum.

To update, use **Update to x.y.z** in the menu when deskgear offers it, or `git pull` and run `install.ps1` again. To uninstall:

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall
```

> [!TIP]
> If an icon ends up hidden under the `^` arrow, go to **Settings → Personalization → Taskbar → Other system tray icons** and turn on **deskgear-battery**.

## FAQ

<details>
<summary><b>The headset percentage jumps around while charging. Is that a bug?</b></summary>

<br>

No. The headset reports its own estimate based on voltage, and the charger raises the voltage. While plugged in the number can stall, then jump up and reach 100% early. After unplugging, it settles to the real value within a few minutes. In one test it read 100% while charging and settled at 86%.

That's why deskgear shows ⚡ instead of the headset's number while it charges, and a faded number for the first minutes after unplugging. It turns solid once the value stops dropping, after 3 to 15 minutes.
</details>

<details>
<summary><b>How is "time left" calculated?</b></summary>

<br>

At first it uses the rated battery life (50 h for the PRO X 2). As you use the device, deskgear measures how fast the percentage actually drops. It only counts steady use, never charging, settling or time the device was off. After a few hours of use the tooltip switches to that rate and says *from your usage*. The rate is kept in `%LOCALAPPDATA%\deskgear\learned.txt` and survives restarts. Delete that file to start over. The mouse has no rated figure, so its time left only appears once it has been learned.
</details>

<details>
<summary><b>The mouse reading sometimes takes a few seconds to update.</b></summary>

<br>

A 2.4 GHz mouse only talks to its receiver while it moves, to save power, so an idle mouse rarely answers. deskgear keeps the last value, re-reads the moment you move the mouse, and polls quickly right after you put it down. A mouse placed on its charging dock shows as charging in about 5–7 seconds.
</details>

<details>
<summary><b>Does the mic indicator see Discord's mute button?</b></summary>

<br>

No. Discord, Teams and similar apps mute inside the app; the mic keeps sending sound to them, so nothing outside the app can tell. deskgear sees your headset's mute button and Windows' own mute.
</details>

<details>
<summary><b>Is it safe? Can it break my device settings?</b></summary>

<br>

Every request deskgear sends is a read. It never writes settings such as DPI, sidetone, EQ or lighting. It can run alongside the vendor apps.
</details>

<details>
<summary><b>How do I check what it detects?</b></summary>

<br>

- `deskgear-battery.exe --test C:\some\folder` writes `status.txt` (what was detected) and `icons.bmp` (an icon preview) to that folder.
- While running, the app logs mouse battery changes, headset settling and mic mute changes to `%LOCALAPPDATA%\deskgear\log.txt`.
</details>

## For developers

deskgear is a Cargo workspace. The device libraries don't depend on the app, so you can use one on its own:

| Crate | What it does |
|---|---|
| [`crates/logitech-centurion`](crates/logitech-centurion) | Battery and charging state of Logitech Centurion headsets (PRO X 2 LIGHTSPEED) |
| [`crates/mchose-hid`](crates/mchose-hid) | Battery and charging state of MCHOSE wireless mice |
| [`apps/battery-tray`](apps/battery-tray) | The `deskgear-battery` tray app |

```rust
let api = hidapi::HidApi::new()?;
if let Some(rx) = mchose_hid::Receiver::open(&api) {
    if let Some(b) = rx.query_battery()? {
        println!("{}: {}% charging={}", rx.name(), b.percent, b.charging);
    }
}
```

```powershell
cargo test                                                       # unit tests use real hardware captures
powershell -ExecutionPolicy Bypass -File docs\images\make-images.ps1   # regenerate README images
```

The byte-level protocols, with captures from real hardware, are in [`docs/PROTOCOLS.md`](docs/PROTOCOLS.md).

Contributions go through pull requests to `main`, which need the CI check (build, tests and
clippy) to pass. Commit messages and pull request titles follow
[Conventional Commits](https://www.conventionalcommits.org/), and releases are tagged with
[Semantic Versioning](https://semver.org/) and recorded in [`CHANGELOG.md`](CHANGELOG.md).
To release, bump `version` in the root `Cargo.toml` and add its changelog section in the pull
request, then tag the merged commit (`git tag -a vX.Y.Z -m vX.Y.Z && git push origin vX.Y.Z`);
the [Release workflow](.github/workflows/release.yml) builds and publishes the exe.

## Credits

The protocols were reverse-engineered by others first. deskgear is an independent implementation: it uses the protocol facts (which bytes to send and where each value is), verified on real hardware, and contains no code from these projects.

| Project | License | Contribution |
|---|---|---|
| [Sapd/HeadsetControl](https://github.com/Sapd/HeadsetControl) | GPL-3.0 | Logitech PRO X 2 LIGHTSPEED battery protocol |
| [icepie/mchose-linux](https://github.com/icepie/mchose-linux) | MIT | MCHOSE `0x11` feature-report protocol |
| [LORQAQ/mchose-tray](https://github.com/LORQAQ/mchose-tray) | MIT | MCHOSE model IDs and protocol notes |
| [QPRS-6/mchose_battery](https://github.com/QPRS-6/mchose_battery) | MIT | MCHOSE reply layout cross-check |

## License

[MIT](LICENSE)
