# Protocols

Byte-level notes for the devices deskgear supports. Every sample below was captured on real hardware while building this project. Earlier reverse-engineering work is credited in each section.

All requests deskgear sends are **read-only**.

---

## Logitech PRO X 2 LIGHTSPEED (Centurion)

**Source:** [Sapd/HeadsetControl](https://github.com/Sapd/HeadsetControl), `lib/devices/logitech_gpro_x2_lightspeed.hpp` and `lib/devices/protocols/logitech_centurion_protocol.hpp`.

**Transport:** receiver `046D:0AF7`, interface 3, the HID collection with **usage page `0xFFA0`, usage `0x0001`**. Input and output reports are 64 bytes and start with report ID `0x51`.

**Framing:** `51 <len> 00 <payload…>`, where `len` is the payload length + 1, zero-padded to 64 bytes. The headset sits behind the receiver's **bridge** feature (index `0x03`). A bridge request is `[bridge_idx, fn<<4 | sw_id, 00, sub_len, 00, feature_idx, fn<<4 | sw_id, params…]`.

### Battery request

```
51 08 00 03 1A 00 03 00 04 0A   (+ zero padding to 64 bytes)
```

This reads feature index `0x04` (`0x0104`, battery state of charge), function 0, software ID `0x0A`, through the bridge.

The receiver first acknowledges with `51 03 00 03 1A …`. The headset's answer follows:

```
51 0B 00 03 10 00 06 00 04 0A 22 22 02
                              │  │  └ state: 0 = discharging, 1/2 = charging
                              │  └─── (same value; meaning unknown)
                              └────── battery percent (0x22 = 34%)
```

If the headset is off, only the acknowledgement arrives. deskgear treats about 5 s without a battery reply as "off".

**Power events:** `51 05 …` with byte 6 = `00` means the headset was switched off, and any other value means it was switched on.

### Feature table (as reported by this headset)

Enumerated with the read-only FeatureSet functions: root `getFeature(0x0001)`, then `getCount` and `getFeatureID(i)`.

| Index | ID | Name (from HeadsetControl) | Function 0 reply (no params) |
|---|---|---|---|
| 0 | `0x0000` | Root | |
| 1 | `0x0001` | FeatureSet | |
| 2 | `0x0101` | unknown | error `0x0B` (also with params `00` and `00 00`) |
| 3 | `0x0100` | unknown | `1A FF 05 08 00 00 00 00` |
| 4 | `0x0104` | Battery SoC | `53 53 00` (83%, discharging) |
| 5 | `0x010A` | unknown | error `0x03` (also with params `00` and `00 00`) |
| 6 | `0x0108` | Auto sleep | |
| 7 | `0x0604` | Sidetone | |
| 8 | `0x0602` | unknown | `01` |
| 9 | `0x0636` | Onboard EQ | |

Function numbers mean different things on different features: function 1 is a read on FeatureSet but a **write** on Auto sleep and Sidetone. On every documented feature, function 0 is a read, which is why only function 0 was tried on the unknown ones. Don't call higher functions on unknown features blindly.

**No battery voltage found.** None of the function-0 replies looks like a cell voltage (~3700–4200 mV). A raw voltage reading, if the headset has one, would sit behind a higher function number, which can't be probed safely without documentation.

An error reply looks like `51 0A 00 03 10 00 05 00 FF <idx> <fn|sw> <code>`.

### Observed behaviour

The percentage is the headset's own estimate based on voltage, and it reads high while charging. In one session it showed 34% for a while after being plugged in, then climbed to 100% within about 5 minutes. After unplugging it read 100 → 97 → 92 → 88 → 86% over 5 minutes, then held at 86%.

How the tray app handles this (`apps/battery-tray/src/battery.rs`):

- **While charging,** it shows ⚡ instead of the reported figure.
- **After unplugging,** it polls every 20 s and marks the value as *settling* (faded). Settling ends once the value has held for 2 minutes, but no earlier than 3 minutes after unplugging, and after 15 minutes at the latest.
- **While discharging,** the shown value never rises. A rise is only believed when it is at least 5 points and seen 3 times in a row.
- **No "charged" notification.** 100% can appear long before the battery is full, and no "full" value of the state byte is known (only `0`, `1` and `2`).
- **Time left** comes from the observed drop over continuous use. A pair of readings more than 3 minutes apart (10 minutes for the mouse) doesn't count. Roughly the last 60 h of use is kept. The rated 50 h is used until at least 8 points of drop over 2 h have been seen.

---

## MCHOSE wireless mice (`0x11` protocol)

**Sources:** [icepie/mchose-linux](https://github.com/icepie/mchose-linux) `PROTOCOL.md`, [LORQAQ/mchose-tray](https://github.com/LORQAQ/mchose-tray) `docs/PROTOCOL.md`, [QPRS-6/mchose_battery](https://github.com/QPRS-6/mchose_battery).

**Transport:** receiver (tested: `5253:1020` "MCHOSE K7 Ultra"), interface 2, the collection with **usage page `0xFF01`, usage `0x0001`**. 65-byte **feature** reports (`HidD_SetFeature` / `HidD_GetFeature`), report ID `0x11`. The sibling collection `0xFF0B` / `0x0104` rejects these requests.

### Device-info request (command `0x06`)

Every payload byte is XORed with `0xFF`; the report ID is not:

```
11 F9 FF FF FF … FF          (65 bytes; F9 = 06 ^ FF)
```

Then poll `GetFeature(0x11)` for a few hundred milliseconds.

### Reply

The receiver **alternates** between an encoded copy (byte 1 = `F9`, payload XOR `FF`) and a plain copy (byte 1 = `06`) of the same reply. Decoded:

```
11 06 37 38 50 41 1C 05 05 00 09 2E 01 2E
      └─┬─┘ └─┬─┘ └───┬─────┘ │  │  └ charging: 1 = yes, 0 = no
       VID   PID    firmware  │  └─── battery percent (0x2E = 46%)
     3837   4150              └────── flags: bits 0-2 = mode
                                       (0 USB, 1 2.4G, 2 BT, 6 sleep, 7 off)
```

The VID/PID belong to the mouse itself: `3837:4150` is the K7 Ultra. A decoded VID of `0000` means there is no answer from the mouse yet.

### Observed behaviour

- **Idle mice rarely answer.** The mouse only talks to its receiver while it moves, plus an occasional keep-alive. Over 40 queries: about 5 out of 8 answered while the mouse was moving, and about 5 out of 32 while it was still. Keep the last value and retry, ideally right after the cursor moves.
- **MagDock charging:** the dock (`3837:1012`) doesn't create a new USB path for the mouse. The charging flag comes through the receiver as shown above. The mouse reports `charging = 1` a few seconds after touching the dock contacts. Polling every ~3 s right after it is put down catches this in about 4–7 s.
- **Percentage while charging:** the mouse read the same just before, during and just after a short stay on the dock (51%), so it isn't inflated the way the headset's is. The "charged" notification relies on this and on the charging flag. The moment it reaches 100% on the dock has not been captured, nor whether the flag stays at `1` once full, so deskgear also accepts 100% in the first reading after the flag clears.

---

## Microphone mute detection

**Problem:** the PRO X 2 LIGHTSPEED mutes in hardware. The mute button beeps in the headset and silences the mic, but nothing is reported to the PC: no HID report on any of the receiver's collections, no change in the Centurion features, and the Windows endpoint mute flag stays off. All of this was verified by watching every channel while toggling mute.

**Observation:** a hardware-muted mic delivers **exact digital zeros**, while a live one always carries a small noise floor, even in a silent room. Measured on the PRO X 2 with a 48 kHz float capture stream: peaks of about `1e-7`–`1e-3` when live, and exactly `0.0` when muted. Over 13 mute/unmute toggles, every one matched.

**Method used by deskgear:**

1. Pick the capture endpoint: one whose name contains `PRO X 2`, otherwise the default communications mic. Virtual mics (NVIDIA Broadcast, Voicemeeter, …) are skipped, because they gate silence to exact zero themselves.
2. Every second, check `IAudioSessionManager2` for an **active capture session**, meaning some app is using the mic. The endpoint meter only carries data while a stream is running, so the state only means something then.
3. Only while a session is active, every 100 ms read `IAudioMeterInformation::GetPeakValue()`. If the peak stays `0.0` for 800 ms, the mic is **muted**; any non-zero peak means **live**. `IAudioEndpointVolume::GetMute()` (the Windows mute) also counts as muted.

deskgear never opens a capture stream itself, so the Windows "microphone in use" indicator isn't triggered by it. While idle, the monitor wakes once a second to check for active sessions. A rescan of the same active microphone keeps the silence timer running.

**Limits:** app-level mutes (Discord, Teams, …) can't be seen, because the mic keeps sending audio to the app.
