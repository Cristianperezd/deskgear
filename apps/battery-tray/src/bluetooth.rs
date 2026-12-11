//! Battery levels Windows itself knows about for Bluetooth devices (hands-free headsets,
//! BLE devices). Windows keeps the last value after a device disconnects, so only devices
//! whose `DEV_<address>` node reports "connected" are returned.

use crate::devices::Reading;
use crate::win::wide;
use std::collections::HashMap;
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::DEVPROPKEY;

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };
const FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

pub fn read() -> Vec<Reading> {
    let mut connected: HashMap<String, String> = HashMap::new(); // address -> name
    let mut battery: Vec<(String, u8)> = Vec::new();
    for enumerator in ["BTHENUM", "BTHLE"] {
        for dev in present_devices(enumerator) {
            let Some(addr) = bt_address(&dev.id) else { continue };
            if dev.id.to_ascii_uppercase().contains("\\DEV_") && dev.connected {
                connected.insert(addr.clone(), dev.name.clone());
            }
            if let Some(b) = dev.battery.filter(|b| *b <= 100) {
                battery.push((addr, b));
            }
        }
    }
    let mut out: Vec<Reading> = Vec::new();
    for (addr, pct) in battery {
        if let Some(name) = connected.get(&addr) {
            if !out.iter().any(|r| &r.name == name) {
                out.push(Reading { name: name.clone(), present: true, percent: Some(pct), ..Default::default() });
            }
        }
    }
    out
}

/// Extracts the 12-hex-digit Bluetooth address from an instance id such as
/// `BTHENUM\DEV_1211CCBE90A8\...` or `BTHENUM\{...}_VID&..._PID&...\8&..&0&1211CCBE90A8_C00000000`.
fn bt_address(id: &str) -> Option<String> {
    let up = id.to_ascii_uppercase();
    let b = up.as_bytes();
    let is_hex12 = |s: usize| s + 12 <= b.len() && b[s..s + 12].iter().all(|c| c.is_ascii_hexdigit());
    if let Some(i) = up.find("DEV_") {
        if is_hex12(i + 4) {
            return Some(up[i + 4..i + 16].to_string());
        }
    }
    for (i, _) in up.match_indices('&') {
        if is_hex12(i + 1) && b.get(i + 13) == Some(&b'_') {
            return Some(up[i + 1..i + 13].to_string());
        }
    }
    None
}

struct Dev {
    id: String,
    name: String,
    battery: Option<u8>,
    connected: bool,
}

fn present_devices(enumerator: &str) -> Vec<Dev> {
    let mut out = Vec::new();
    unsafe {
        let en = wide(enumerator);
        let set = SetupDiGetClassDevsW(std::ptr::null(), en.as_ptr(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_ALLCLASSES);
        if set == -1 {
            return out;
        }
        let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
        let mut i = 0;
        while SetupDiEnumDeviceInfo(set, i, &mut info) != 0 {
            i += 1;
            let mut idbuf = [0u16; 512];
            let mut req = 0u32;
            if SetupDiGetDeviceInstanceIdW(set, &info, idbuf.as_mut_ptr(), idbuf.len() as u32, &mut req) == 0 {
                continue;
            }
            let id = String::from_utf16_lossy(&idbuf[..(req as usize).saturating_sub(1)]);
            let name = prop(set, &info, &FRIENDLY_NAME)
                .map(|b| {
                    let w: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    String::from_utf16_lossy(&w).trim_end_matches('\0').to_string()
                })
                .unwrap_or_else(|| id.clone());
            let battery = prop(set, &info, &BATTERY).and_then(|b| b.first().copied());
            let connected = prop(set, &info, &CONNECTED).is_some_and(|b| b.first().is_some_and(|v| *v != 0));
            out.push(Dev { id, name, battery, connected });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

unsafe fn prop(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut ty = 0u32;
    let mut buf = [0u8; 512];
    let mut req = 0u32;
    if SetupDiGetDevicePropertyW(set, info, key, &mut ty, buf.as_mut_ptr(), buf.len() as u32, &mut req, 0) == 0 {
        return None;
    }
    Some(buf[..req as usize].to_vec())
}

#[cfg(test)]
mod tests {
    use super::bt_address;
    #[test]
    fn addresses() {
        assert_eq!(bt_address(r"BTHENUM\DEV_1211CCBE90A8\8&3A358462&0&BLUETOOTHDEVICE_1211CCBE90A8").as_deref(), Some("1211CCBE90A8"));
        assert_eq!(
            bt_address(r"BTHENUM\{0000111E-0000-1000-8000-00805F9B34FB}_VID&00010642_PID&0220\8&3A358462&0&1211CCBE90A8_C00000000").as_deref(),
            Some("1211CCBE90A8")
        );
        assert_eq!(bt_address(r"BTHLE\DEV_0C3526C94438\8&29AF66F1&2&0C3526C94438").as_deref(), Some("0C3526C94438"));
    }
}
