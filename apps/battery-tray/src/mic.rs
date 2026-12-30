//! Microphone mute detection.
//!
//! Many headsets (e.g. the PRO X 2 LIGHTSPEED) mute in hardware and never tell the PC: the
//! button only makes the mic send digital silence. An unmuted mic always carries some noise
//! floor (peak > 0 even in a silent room), while a hardware-muted one sends exact zeros. So we
//! read the endpoint's peak meter, which Windows computes anyway; we never open the mic
//! ourselves, so this doesn't trigger the "microphone in use" privacy indicator.
//!
//! The meter only has data while some app is capturing, so the state is only meaningful (and
//! the tray icon only shown) while the mic is in use by another app.

use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToBSTR;
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MicState {
    /// Endpoint name, e.g. "Microphone (PRO X 2 LIGHTSPEED)".
    pub name: String,
    /// A suitable microphone was found.
    pub present: bool,
    /// Some app is currently capturing from it (only then is `muted` meaningful).
    pub in_use: bool,
    /// Muted: either exact digital silence (hardware mute) or muted in Windows.
    pub muted: bool,
    /// Muted in Windows (as opposed to the headset's own mute button).
    pub windows_muted: bool,
}

/// Microphones we know send exact zeros when muted. Preferred over the default device.
const PREFERRED: &[&str] = &["PRO X 2"];
/// Virtual mics often gate silence to exact zeros, which would look like "muted".
const AVOID: &[&str] = &["broadcast", "virtual", "voicemeeter", "vb-audio", "droidcam"];

const SAMPLE_EVERY: Duration = Duration::from_millis(100);
const MUTED_AFTER: Duration = Duration::from_millis(800);
const SESSIONS_EVERY: Duration = Duration::from_secs(1);
const RESCAN_EVERY: Duration = Duration::from_secs(30);

pub fn start() -> Arc<Mutex<MicState>> {
    let state = Arc::new(Mutex::new(MicState::default()));
    let s = state.clone();
    std::thread::spawn(move || unsafe { run(&s) });
    state
}

struct Endpoint {
    name: String,
    meter: IAudioMeterInformation,
    volume: IAudioEndpointVolume,
    sessions: IAudioSessionManager2,
}

unsafe fn run(state: &Mutex<MicState>) {
    if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
        return;
    }
    let enumerator: IMMDeviceEnumerator = loop {
        match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(e) => break e,
            Err(_) => sleep(RESCAN_EVERY),
        }
    };
    let mut last_signal = None;
    loop {
        match find_endpoint(&enumerator) {
            Some(ep) => {
                if monitor(&ep, state, &mut last_signal).is_err() {
                    // The endpoint went away (e.g. unplugged): drop its stale state and wait a
                    // moment, so an endpoint that keeps failing doesn't turn this into a busy loop.
                    *state.lock().unwrap() = MicState::default();
                    sleep(Duration::from_secs(1));
                }
            }
            None => {
                *state.lock().unwrap() = MicState::default();
                sleep(Duration::from_secs(5));
            }
        }
    }
}

/// Watches one endpoint until it errors (unplugged) or it's time to look for a better one.
unsafe fn monitor(ep: &Endpoint, state: &Mutex<MicState>, last_signal: &mut Option<Instant>) -> windows::core::Result<()> {
    let started = Instant::now();
    // Keep even a partial stretch of silence across the periodic endpoint scan.
    *last_signal = resume_signal(&state.lock().unwrap(), &ep.name, *last_signal);
    let mut in_use = false;
    let mut sessions_checked: Option<Instant> = None;
    while started.elapsed() < RESCAN_EVERY {
        let now = Instant::now();
        if sessions_checked.is_none_or(|t| now - t >= SESSIONS_EVERY) {
            sessions_checked = Some(now);
            in_use = any_session_active(&ep.sessions)?;
        }
        let peak = if in_use { Some(ep.meter.GetPeakValue()?) } else { None };
        let silent = silent_for_mute(last_signal, now, peak);
        let windows_muted = in_use && ep.volume.GetMute()?.as_bool();
        let muted = windows_muted || silent;
        let new = MicState { name: ep.name.clone(), present: true, in_use, muted, windows_muted };
        {
            let mut s = state.lock().unwrap();
            if *s != new {
                if s.muted != new.muted && new.in_use {
                    crate::log::line(&format!("mic: {}", if new.muted { "muted" } else { "live" }));
                }
                *s = new;
            }
        }
        sleep(if in_use { SAMPLE_EVERY } else { SESSIONS_EVERY });
    }
    Ok(())
}

fn resume_signal(prev: &MicState, name: &str, signal: Option<Instant>) -> Option<Instant> {
    signal.filter(|_| prev.in_use && prev.name == name)
}

/// No active session means the meter has no data. Give each new session a full
/// MUTED_AFTER interval before treating digital silence as a hardware mute.
fn silent_for_mute(last_signal: &mut Option<Instant>, now: Instant, peak: Option<f32>) -> bool {
    let Some(peak) = peak else {
        *last_signal = None;
        return false;
    };
    if peak > 0.0 {
        *last_signal = Some(now);
    }
    now - *last_signal.get_or_insert(now) >= MUTED_AFTER
}

unsafe fn any_session_active(sessions: &IAudioSessionManager2) -> windows::core::Result<bool> {
    let list = sessions.GetSessionEnumerator()?;
    for i in 0..list.GetCount()? {
        if list.GetSession(i)?.GetState()? == AudioSessionStateActive {
            return Ok(true);
        }
    }
    Ok(false)
}

unsafe fn find_endpoint(enumerator: &IMMDeviceEnumerator) -> Option<Endpoint> {
    let devices = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).ok()?;
    let mut chosen: Option<(IMMDevice, String)> = None;
    for i in 0..devices.GetCount().ok()? {
        let Ok(dev) = devices.Item(i) else { continue };
        let name = device_name(&dev).unwrap_or_default();
        if PREFERRED.iter().any(|p| name.contains(p)) {
            chosen = Some((dev, name));
            break;
        }
    }
    if chosen.is_none() {
        // Fall back to the default communications mic, unless it's a virtual one.
        if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications) {
            let name = device_name(&dev).unwrap_or_default();
            let lower = name.to_lowercase();
            if !AVOID.iter().any(|a| lower.contains(a)) {
                chosen = Some((dev, name));
            }
        }
    }
    let (dev, name) = chosen?;
    Some(Endpoint {
        name,
        meter: dev.Activate(CLSCTX_ALL, None).ok()?,
        volume: dev.Activate(CLSCTX_ALL, None).ok()?,
        sessions: dev.Activate(CLSCTX_ALL, None).ok()?,
    })
}

unsafe fn device_name(dev: &IMMDevice) -> Option<String> {
    let store = dev.OpenPropertyStore(STGM_READ).ok()?;
    let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
    PropVariantToBSTR(&value).ok().map(|b| String::from_utf16_lossy(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescan_keeps_partial_silence() {
        let start = Instant::now();
        let mut signal = None;
        assert!(!silent_for_mute(&mut signal, start, Some(0.1)));
        let scan = start + Duration::from_millis(700);
        assert!(!silent_for_mute(&mut signal, scan, Some(0.0)));
        let prev = MicState { name: "mic".into(), present: true, in_use: true, ..Default::default() };
        assert_eq!(resume_signal(&prev, "other", signal), None);
        signal = resume_signal(&prev, "mic", signal);
        assert!(silent_for_mute(&mut signal, scan + SAMPLE_EVERY, Some(0.0)));
        assert!(!silent_for_mute(&mut signal, scan + SAMPLE_EVERY * 2, Some(1e-7)));
    }

    #[test]
    fn idle_time_does_not_count_as_silence() {
        let start = Instant::now();
        let mut signal = Some(start);
        assert!(!silent_for_mute(&mut signal, start + MUTED_AFTER, None));
        assert!(!silent_for_mute(&mut signal, start + RESCAN_EVERY, Some(0.0)));
    }
}
