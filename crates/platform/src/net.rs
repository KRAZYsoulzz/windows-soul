//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::GenericAttributeProfile::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WifiSecurity {
    #[default]
    Open,
    Owe,
    WpaPsk,
    Wpa2Psk,
    Wpa3Sae,
    Enterprise,
}

impl WifiSecurity {
    pub fn from_wlan(secure: bool, auth: DOT11_AUTH_ALGORITHM) -> Self {
        match auth {
            DOT11_AUTH_ALGO_WPA3_SAE => Self::Wpa3Sae,
            DOT11_AUTH_ALGO_RSNA_PSK => Self::Wpa2Psk,
            DOT11_AUTH_ALGO_WPA_PSK => Self::WpaPsk,
            DOT11_AUTH_ALGO_OWE => Self::Owe,
            DOT11_AUTH_ALGO_RSNA | DOT11_AUTH_ALGO_WPA3_ENT | DOT11_AUTH_ALGO_WPA3_ENT_192 | DOT11_AUTH_ALGO_WPA => Self::Enterprise,
            DOT11_AUTH_ALGO_80211_OPEN if !secure => Self::Open,
            _ if secure => Self::Wpa2Psk,
            _ => Self::Open,
        }
    }

    pub fn is_enterprise(self) -> bool {
        matches!(self, Self::Enterprise)
    }

    pub fn needs_password(self) -> bool {
        matches!(self, Self::WpaPsk | Self::Wpa2Psk | Self::Wpa3Sae)
    }

    fn rank(self) -> u8 {
        match self {
            Self::Open => 0,
            Self::Owe => 1,
            Self::WpaPsk => 2,
            Self::Wpa2Psk => 3,
            Self::Wpa3Sae => 4,
            Self::Enterprise => 5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WifiCipher {
    #[default]
    None,
    Tkip,
    Aes,
    Gcmp256,
}

impl WifiCipher {
    pub fn from_wlan(cipher: DOT11_CIPHER_ALGORITHM) -> Self {
        match cipher {
            DOT11_CIPHER_ALGO_GCMP_256 => Self::Gcmp256,
            DOT11_CIPHER_ALGO_CCMP | DOT11_CIPHER_ALGO_CCMP_256 | DOT11_CIPHER_ALGO_GCMP => Self::Aes,
            DOT11_CIPHER_ALGO_TKIP => Self::Tkip,
            _ => Self::None,
        }
    }

    fn xml_name(self, security: WifiSecurity) -> &'static str {
        match security {
            WifiSecurity::Open => "none",
            WifiSecurity::Owe => "AES",
            WifiSecurity::Wpa3Sae => match self {
                Self::Gcmp256 => "GCMP256",
                _ => "AES",
            },
            WifiSecurity::Wpa2Psk => match self {
                Self::Tkip => "TKIP",
                _ => "AES",
            },
            WifiSecurity::WpaPsk => match self {
                Self::Tkip => "TKIP",
                _ => "AES",
            },
            WifiSecurity::Enterprise => "AES",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub security: WifiSecurity,
    pub cipher: WifiCipher,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BluetoothTransport {
    /// Classic Bluetooth (BR/EDR) audio device that supports direct service toggling.
    ClassicAudio,
    /// Classic Bluetooth (BR/EDR) non-audio device (e.g. HID) managed by Windows Settings.
    ClassicOther,
    /// Bluetooth Low Energy (BLE) device managed by Windows Settings.
    #[default]
    Ble,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub id: String,
    /// BLE WinRT device id for GATT queries (set for BLE devices and dual-mode devices).
    pub ble_id: Option<String>,
    pub name: String,
    /// Bluetooth MAC address from `System.Devices.Aep.DeviceAddress`.
    pub address: String,
    /// Windows container GUID from `System.Devices.ContainerId`.
    pub container_id: String,
    pub transport: BluetoothTransport,
    pub connected: bool,
    pub battery: Option<u8>,
}

impl Bluetooth {
    pub fn can_toggle(&self) -> bool {
        self.transport == BluetoothTransport::ClassicAudio
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothToggleOutcome {
    pub name: String,
    pub connect: bool,
    pub started: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// Local IPv4 address of the active adapter.
    pub local_ip: String,
    /// Adapter link speed in Mbps.
    pub link_mbps: u64,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for networks and devices.
    Scan,
    WifiPower(bool),
    BluetoothPower(bool),
    /// Toggle connection of a paired classic Bluetooth audio device by MAC address and display name.
    BluetoothToggle(String, String, bool),
    Connect(String, Option<String>),
    /// Delete a saved Windows WLAN profile by profile name.
    Forget(String),
    /// See whether joining this network has worked; so many looks are left.
    Check(String, u8),
    Disconnect,
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars, n.local_ip, n.link_mbps) = (false, String::new(), false, 0, String::new(), 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
    let (ip, mbps) = adapter_details();
    (n.local_ip, n.link_mbps) = (ip, mbps);
}

fn adapter_details() -> (String, u64) {
    use windows::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let mut idx = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut idx) != 0 {
            return (String::new(), 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: idx, ..Default::default() };
        let mbps = if GetIfEntry2(&mut row).is_ok() { row.TransmitLinkSpeed / 1_000_000 } else { 0 };
        let mut size = 0u32;
        let _ = GetIpAddrTable(None, &mut size, false);
        let mut ip = String::new();
        if size > 0 {
            let mut buf = vec![0u8; size as usize];
            if GetIpAddrTable(Some(buf.as_mut_ptr() as *mut MIB_IPADDRTABLE), &mut size, false) == 0 {
                let tbl = &*(buf.as_ptr() as *const MIB_IPADDRTABLE);
                let rows = std::slice::from_raw_parts(tbl.table.as_ptr(), tbl.dwNumEntries as usize);
                if let Some(r) = rows.iter().find(|r| r.dwIndex == idx) {
                    let b = r.dwAddr.to_le_bytes();
                    ip = format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3]);
                }
            }
        }
        (ip, mbps)
    }
}

/// Measure round-trip latency in milliseconds via native TCP connect to Cloudflare 1.1.1.1:443 (only while Network panel is open).
pub fn ping_ms() -> Option<u32> {
    use std::net::{SocketAddr, TcpStream};
    let addr: SocketAddr = "1.1.1.1:443".parse().ok()?;
    let t0 = std::time::Instant::now();
    TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).ok()?;
    Some(t0.elapsed().as_millis().max(1) as u32)
}

/// Flush the Windows DNS resolver cache natively via `dnsapi.dll` (zero console window).
pub fn flush_dns() -> bool {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe {
        let Ok(dll) = LoadLibraryExW(w!("dnsapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(p) = GetProcAddress(dll, s!("DnsFlushResolverCache")) else { return false };
        let f: unsafe extern "system" fn() -> BOOL = std::mem::transmute(p);
        f().as_bool()
    }
}

#[repr(C)]
struct BtSearch {
    size: u32,
    f_return_authenticated: BOOL,
    f_return_remembered: BOOL,
    f_return_unknown: BOOL,
    f_return_connected: BOOL,
    f_issue_inquiry: BOOL,
    c_timeout_multiplier: u8,
    h_radio: HANDLE,
}
#[repr(C)]
struct BtDevInfo {
    size: u32,
    address: u64,
    class_of_device: u32,
    f_connected: BOOL,
    f_remembered: BOOL,
    f_authenticated: BOOL,
    st_last_seen: windows::Win32::Foundation::SYSTEMTIME,
    st_last_used: windows::Win32::Foundation::SYSTEMTIME,
    sz_name: [u16; 248],
}

fn normalize_bt_address(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_hexdigit()).map(|c| c.to_ascii_uppercase()).collect()
}

fn parse_bt_address(s: &str) -> Option<u64> {
    let hex = normalize_bt_address(s);
    if hex.len() != 12 {
        return None;
    }
    u64::from_str_radix(&hex, 16).ok()
}

/// Returns true when a Classic Bluetooth Class of Device indicates an audio device
/// (Major Device Class Audio/Video `0x04` or Major Service Class Audio bit 21).
fn is_classic_audio_cod(cod: u32) -> bool {
    let major_device_class = (cod >> 8) & 0x1F;
    let audio_service = (cod & 0x20_0000) != 0;
    major_device_class == 0x04 || audio_service
}

fn classic_devices_cod() -> HashMap<u64, u32> {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    type FindFirst = unsafe extern "system" fn(*const BtSearch, *mut BtDevInfo) -> HANDLE;
    type FindNext = unsafe extern "system" fn(HANDLE, *mut BtDevInfo) -> BOOL;
    type FindClose = unsafe extern "system" fn(HANDLE) -> BOOL;

    let mut map = HashMap::new();
    unsafe {
        if let Ok(dll) = LoadLibraryExW(w!("BluetoothApis.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            let f1 = GetProcAddress(dll, s!("BluetoothFindFirstDevice"));
            let f2 = GetProcAddress(dll, s!("BluetoothFindNextDevice"));
            let f3 = GetProcAddress(dll, s!("BluetoothFindDeviceClose"));
            if let (Some(f1), Some(f2), Some(f3)) = (f1, f2, f3) {
                let find_first: FindFirst = std::mem::transmute(f1);
                let find_next: FindNext = std::mem::transmute(f2);
                let find_close: FindClose = std::mem::transmute(f3);
                let params = BtSearch {
                    size: size_of::<BtSearch>() as u32,
                    f_return_authenticated: true.into(),
                    f_return_remembered: true.into(),
                    f_return_unknown: false.into(),
                    f_return_connected: true.into(),
                    f_issue_inquiry: false.into(),
                    c_timeout_multiplier: 0,
                    h_radio: HANDLE::default(),
                };
                let mut info: BtDevInfo = std::mem::zeroed();
                info.size = size_of::<BtDevInfo>() as u32;
                let h = find_first(&params, &mut info);
                if !h.is_invalid() {
                    loop {
                        map.insert(info.address, info.class_of_device);
                        if !find_next(h, &mut info).as_bool() {
                            break;
                        }
                    }
                    let _ = find_close(h);
                }
            }
        }
    }
    map
}

/// Toggle paired Classic Bluetooth audio services (Audio Sink / Hands-Free) via BluetoothApis.dll,
/// matching by Bluetooth MAC address. Returns `true` only when a real service state change succeeded;
/// otherwise opens Windows Bluetooth Settings and returns `false`.
fn toggle_bluetooth_device(address: &str, name: &str, connect: bool) -> bool {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    type FindFirst = unsafe extern "system" fn(*const BtSearch, *mut BtDevInfo) -> HANDLE;
    type FindNext = unsafe extern "system" fn(HANDLE, *mut BtDevInfo) -> BOOL;
    type FindClose = unsafe extern "system" fn(HANDLE) -> BOOL;
    type SetSvc = unsafe extern "system" fn(HANDLE, *const BtDevInfo, *const GUID, u32) -> u32;

    let target_addr = parse_bt_address(address);
    let mut acted = false;
    unsafe {
        if let Ok(dll) = LoadLibraryExW(w!("BluetoothApis.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            let f1 = GetProcAddress(dll, s!("BluetoothFindFirstDevice"));
            let f2 = GetProcAddress(dll, s!("BluetoothFindNextDevice"));
            let f3 = GetProcAddress(dll, s!("BluetoothFindDeviceClose"));
            let f4 = GetProcAddress(dll, s!("BluetoothSetServiceState"));
            if let (Some(f1), Some(f2), Some(f3), Some(f4)) = (f1, f2, f3, f4) {
                let find_first: FindFirst = std::mem::transmute(f1);
                let find_next: FindNext = std::mem::transmute(f2);
                let find_close: FindClose = std::mem::transmute(f3);
                let set_svc: SetSvc = std::mem::transmute(f4);
                let params = BtSearch {
                    size: size_of::<BtSearch>() as u32,
                    f_return_authenticated: true.into(),
                    f_return_remembered: true.into(),
                    f_return_unknown: false.into(),
                    f_return_connected: true.into(),
                    f_issue_inquiry: false.into(),
                    c_timeout_multiplier: 0,
                    h_radio: HANDLE::default(),
                };
                let mut info: BtDevInfo = std::mem::zeroed();
                info.size = size_of::<BtDevInfo>() as u32;
                let h = find_first(&params, &mut info);
                if !h.is_invalid() {
                    // AudioSink (A2DP) and HandsFree (HFP) standard Bluetooth service UUIDs.
                    let audio_sink = GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb);
                    let hands_free = GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb);
                    loop {
                        let matched = match target_addr {
                            Some(addr) => info.address == addr,
                            None => !name.is_empty() && crate::util::text(&info.sz_name).eq_ignore_ascii_case(name),
                        };
                        if matched {
                            let flag = if connect { 1u32 } else { 0u32 };
                            for svc in [&audio_sink, &hands_free] {
                                if set_svc(HANDLE::default(), &info, svc, flag) == 0 {
                                    acted = true;
                                }
                            }
                            break;
                        }
                        if !find_next(h, &mut info).as_bool() {
                            break;
                        }
                    }
                    let _ = find_close(h);
                }
            }
        }
    }
    if !acted {
        crate::util::open("ms-settings:bluetooth");
    }
    acted
}

struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let found = (*l).dwNumberOfItems > 0;
            if found {
                w.interface = (*l).InterfaceInfo[0].InterfaceGuid;
            }
            WlanFreeMemory(l as _);
            found.then_some(w)
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Wifi> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let secure = n.bSecurityEnabled.as_bool();
                let security = WifiSecurity::from_wlan(secure, n.dot11DefaultAuthAlgorithm);
                let cipher = WifiCipher::from_wlan(n.dot11DefaultCipherAlgorithm);
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: secure || !matches!(security, WifiSecurity::Open),
                    security,
                    cipher,
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Prefer the stronger security mode.
                        o.secure |= w.secure;
                        if w.security.rank() > o.security.rank() {
                            o.security = w.security;
                            o.cipher = w.cipher;
                        } else if w.security == o.security && o.cipher == WifiCipher::None {
                            o.cipher = w.cipher;
                        }
                        if o.profile.is_empty() {
                            o.profile = w.profile;
                        }
                        o.connected |= w.connected;
                    }
                    None => out.push(w),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|w| (!w.connected, !w.known, std::cmp::Reverse(w.signal)));
            Ok(out)
        }
    }
    fn save(&self, xml: &str, replace: bool) -> std::result::Result<(), WlanProfileError> {
        unsafe {
            let mut why = 0;
            let code = WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why);
            check_wlan_set_profile(code, why, !replace)
        }
    }
    /// `Ok(true)` when a new password is being tried, `Ok(false)` otherwise,
    /// or `Err` if `WlanSetProfile` rejects the generated profile.
    fn connect(&self, ssid: &str, password: Option<&str>) -> std::result::Result<bool, WlanProfileError> {
        let list = self.list().unwrap_or_default();
        // Gone since the list was shown.
        let Some(w) = list.iter().find(|w| w.ssid == ssid) else { return Ok(false) };
        if w.security.is_enterprise() {
            crate::util::open("ms-settings:network-wifi");
            return Ok(false);
        }
        let name = match password {
            Some(p) => {
                self.save(&profile(ssid, p, w.security, w.cipher), true)?;
                ssid
            }
            None if w.known => {
                if w.profile.is_empty() {
                    ssid
                } else {
                    &w.profile
                }
            }
            None if !w.security.needs_password() => {
                self.save(&profile(ssid, "", w.security, w.cipher), false)?;
                ssid
            }
            None => return Ok(false),
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) };
        Ok(password.is_some())
    }
    fn forget(&self, profile: &str) {
        unsafe {
            WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None);
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WlanProfileError {
    code: u32,
    reason: u32,
}

fn check_wlan_set_profile(code: u32, reason: u32, allow_existing: bool) -> std::result::Result<(), WlanProfileError> {
    if code == ERROR_SUCCESS.0 || (allow_existing && code == ERROR_ALREADY_EXISTS.0) {
        Ok(())
    } else {
        Err(WlanProfileError { code, reason })
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn profile(ssid: &str, password: &str, security: WifiSecurity, cipher: WifiCipher) -> String {
    let effective = if password.is_empty() && security.needs_password() { WifiSecurity::Open } else { security };
    let enc = cipher.xml_name(effective);
    let security_xml = match effective {
        WifiSecurity::Open => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
        WifiSecurity::Owe => "<authEncryption><authentication>OWE</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
        WifiSecurity::WpaPsk => format!(
            "<authEncryption><authentication>WPAPSK</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escape_xml(password)
        ),
        WifiSecurity::Wpa2Psk | WifiSecurity::Enterprise => format!(
            "<authEncryption><authentication>WPA2PSK</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escape_xml(password)
        ),
        WifiSecurity::Wpa3Sae => format!(
            "<authEncryption><authentication>WPA3SAE</authentication><encryption>{enc}</encryption><useOneX>false</useOneX><transitionMode xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v4\">true</transitionMode></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escape_xml(password)
        ),
    };
    // Anybody can put up an open or OWE network with the same name, so those are never joined unasked.
    let mode = if effective.needs_password() { "auto" } else { "manual" };
    let s = escape_xml(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security_xml}</security></MSM></WLANProfile>")
}

const BLE_GATT_TIMEOUT: Duration = Duration::from_millis(800);
const BLE_BATTERY_TTL: Duration = Duration::from_secs(30);

type BleBatteryCache = HashMap<String, (Instant, Option<u8>)>;

struct ClassicBatteryEntry {
    container_id: String,
    address: String,
    instance_id: String,
    level: u8,
}

fn instance_id_matches_address(instance_id: &str, address: &str) -> bool {
    let hex = normalize_bt_address(address);
    if hex.len() != 12 {
        return false;
    }
    let upper = instance_id.to_ascii_uppercase();
    upper.match_indices(&hex).any(|(idx, _)| {
        let before_ok = idx == 0 || !upper.as_bytes()[idx - 1].is_ascii_hexdigit();
        let after = idx + hex.len();
        let after_ok = after == upper.len() || !upper.as_bytes()[after].is_ascii_hexdigit();
        before_ok && after_ok
    })
}

fn apply_classic_batteries(devices: &mut [Bluetooth], entries: &[ClassicBatteryEntry]) {
    for entry in entries {
        let level = entry.level.min(100);
        let matched =
            if !entry.container_id.is_empty() { devices.iter_mut().find(|d| d.connected && !d.container_id.is_empty() && d.container_id.eq_ignore_ascii_case(&entry.container_id)) } else { None };
        if let Some(d) = matched {
            d.battery = Some(level);
            continue;
        }
        let entry_addr = normalize_bt_address(&entry.address);
        if entry_addr.len() == 12 {
            if let Some(d) = devices.iter_mut().find(|d| d.connected && normalize_bt_address(&d.address) == entry_addr) {
                d.battery = Some(level);
                continue;
            }
        }
        if let Some(d) = devices.iter_mut().find(|d| d.connected && !d.address.is_empty() && instance_id_matches_address(&entry.instance_id, &d.address)) {
            d.battery = Some(level);
        }
    }
}

fn read_ble_gatt_battery_sync(ble_id: &str) -> Option<u8> {
    let hid = HSTRING::from(ble_id);
    let dev = BluetoothLEDevice::FromIdAsync(&hid).ok()?.join().ok()?;
    let svc_uuid = GattServiceUuids::Battery().ok()?;
    let services_res = dev.GetGattServicesForUuidAsync(svc_uuid).ok()?.join().ok()?;
    if services_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = services_res.Services().ok()?;
    if services.Size().ok()? == 0 {
        return None;
    }
    let svc = services.GetAt(0).ok()?;
    let ch_uuid = GattCharacteristicUuids::BatteryLevel().ok()?;
    let chars_res = svc.GetCharacteristicsForUuidAsync(ch_uuid).ok()?.join().ok()?;
    if chars_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let chars = chars_res.Characteristics().ok()?;
    if chars.Size().ok()? == 0 {
        return None;
    }
    let ch = chars.GetAt(0).ok()?;
    let read_res = ch.ReadValueAsync().ok()?.join().ok()?;
    if read_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buf = read_res.Value().ok()?;
    let reader = DataReader::FromBuffer(&buf).ok()?;
    if reader.UnconsumedBufferLength().ok()? < 1 {
        return None;
    }
    Some(reader.ReadByte().ok()?.min(100))
}

fn read_ble_gatt_battery_bounded(ble_id: &str, timeout: Duration) -> Option<u8> {
    let id = ble_id.to_string();
    let (tx, rx) = channel();
    crate::util::thread("ble-battery", move || {
        let _ = tx.send(read_ble_gatt_battery_sync(&id));
    });
    rx.recv_timeout(timeout).ok().flatten()
}

fn read_ble_battery_cached(ble_id: &str, cache: &mut BleBatteryCache) -> Option<u8> {
    if let Some((at, level)) = cache.get(ble_id) {
        if at.elapsed() < BLE_BATTERY_TTL {
            return *level;
        }
    }
    let level = read_ble_gatt_battery_bounded(ble_id, BLE_GATT_TIMEOUT);
    cache.insert(ble_id.to_string(), (Instant::now(), level));
    level
}

fn prop_string(props: &windows_collections::IMapView<HSTRING, IInspectable>, key: &HSTRING) -> String {
    let Ok(v) = props.Lookup(key) else { return String::new() };
    if let Ok(r) = v.cast::<windows::Foundation::IReference<HSTRING>>() {
        if let Ok(s) = r.Value() {
            return s.to_string();
        }
    }
    if let Ok(r) = v.cast::<windows::Foundation::IReference<GUID>>() {
        if let Ok(g) = r.Value() {
            return format!("{g:?}");
        }
    }
    String::new()
}

fn paired(ble_cache: &mut BleBatteryCache) -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const DEVICE_ADDRESS: &HSTRING = h!("System.Devices.Aep.DeviceAddress");
    const CONTAINER_ID: &HSTRING = h!("System.Devices.ContainerId");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");

    let cod_map = classic_devices_cod();
    let ask = |selector: Result<HSTRING>, is_ble: bool| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), DEVICE_ADDRESS.clone(), CONTAINER_ID.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let p = d.Properties().ok()?;
                let on = p.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                let id = d.Id().ok()?.to_string();
                let address = prop_string(&p, DEVICE_ADDRESS);
                let container_id = prop_string(&p, CONTAINER_ID);
                let transport = if is_ble {
                    BluetoothTransport::Ble
                } else if parse_bt_address(&address).and_then(|a| cod_map.get(&a).copied()).is_some_and(is_classic_audio_cod) {
                    BluetoothTransport::ClassicAudio
                } else {
                    BluetoothTransport::ClassicOther
                };
                Some(Bluetooth { ble_id: is_ble.then(|| id.clone()), id, name: d.Name().ok()?.to_string(), address, container_id, transport, connected: on, battery: None })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true), false).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true), true).unwrap_or_default() {
        let d_addr = normalize_bt_address(&d.address);
        let existing = out.iter_mut().find(|o| {
            (!d.container_id.is_empty() && !o.container_id.is_empty() && o.container_id.eq_ignore_ascii_case(&d.container_id))
                || (d_addr.len() == 12 && normalize_bt_address(&o.address) == d_addr)
                || (d.container_id.is_empty() && d_addr.is_empty() && o.name == d.name)
        });
        match existing {
            Some(o) => {
                o.connected |= d.connected;
                if o.ble_id.is_none() {
                    o.ble_id = d.ble_id;
                }
                if o.address.is_empty() {
                    o.address = d.address;
                }
                if o.container_id.is_empty() {
                    o.container_id = d.container_id;
                }
            }
            None => out.push(d),
        }
    }
    // Prune BLE battery cache entries for devices that are no longer connected.
    let active_ble_ids: std::collections::HashSet<&str> = out.iter().filter(|d| d.connected).filter_map(|d| d.ble_id.as_deref()).collect();
    ble_cache.retain(|k, _| active_ble_ids.contains(k.as_str()));

    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<ClassicBatteryEntry>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone(), CONTAINER_ID.clone(), DEVICE_ADDRESS.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let p = d.Properties().ok()?;
                    let level = p.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some(ClassicBatteryEntry { container_id: prop_string(&p, CONTAINER_ID), address: prop_string(&p, DEVICE_ADDRESS), instance_id: d.Id().ok()?.to_string(), level })
                })
                .collect())
        };
        let entries = levels().unwrap_or_default();
        apply_classic_batteries(&mut out, &entries);

        // Query BLE GATT Battery Service (0x180F / 0x2A19) for connected BLE devices without a battery reading.
        for d in &mut out {
            if d.connected && d.battery.is_none() {
                if let Some(ble_id) = d.ble_id.as_deref() {
                    d.battery = read_ble_battery_cached(ble_id, ble_cache);
                }
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

pub fn start(post: Post<Net>, on_bt_toggle: Post<BluetoothToggleOutcome>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Refresh);
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let mut net = Net::default();
        let mut last = None;
        let mut ble_cache = BleBatteryCache::new();
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan | Cmd::Forget(_));
            match cmd {
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::BluetoothToggle(address, name, on) => {
                    let started = toggle_bluetooth_device(&address, &name, on);
                    on_bt_toggle(BluetoothToggleOutcome { name, connect: on, started });
                    later(&own, 1800, Cmd::Scan);
                }
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    if let Some(w) = Wlan::open() {
                        match w.connect(&ssid, pw.as_deref()) {
                            Ok(true) => later(&own, 1500, Cmd::Check(ssid, 10)),
                            Ok(false) => {}
                            Err(_) => net.failed = Some(ssid),
                        }
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Forget(profile) => {
                    if let Some(w) = Wlan::open() {
                        w.forget(&profile);
                    }
                    if net.failed.as_deref() == Some(profile.as_str()) {
                        net.failed = None;
                    }
                    later(&own, 500, Cmd::Scan);
                }
                Cmd::Check(ssid, left) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if on {
                            later(&own, 0, Cmd::Scan);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1));
                        } else {
                            // A wrong password must not stay, or nobody would be asked for the right one.
                            w.forget(&ssid);
                            net.failed = Some(ssid);
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                _ => {}
            }
            status(&mut net);
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            if scan {
                if let Some(w) = Wlan::open() {
                    unsafe { WlanScan(w.handle, &w.interface, None, None, None) };
                    match w.list() {
                        Ok(l) => (net.networks, net.blocked) = (l, false),
                        Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
                    }
                }
                net.devices = if net.bluetooth == Some(true) { paired(&mut ble_cache) } else { vec![] };
            }
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_break_the_profile() {
        let p = profile("a<b>&\"'c", "p&<'w\"", WifiSecurity::Wpa2Psk, WifiCipher::Aes);
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;&apos;c</name>"));
        assert!(p.contains("<keyMaterial>p&amp;&lt;&apos;w&quot;</keyMaterial>"));
        assert!(p.contains("<connectionMode>auto</connectionMode>"));

        let open = profile("open", "", WifiSecurity::Open, WifiCipher::None);
        assert!(!open.contains("sharedKey"));
        assert!(open.contains("<authentication>open</authentication>"));
        assert!(open.contains("<encryption>none</encryption>"));
        assert!(open.contains("<connectionMode>manual</connectionMode>"));
    }

    #[test]
    fn profile_generates_valid_xml_for_all_security_modes() {
        let wpa3 = profile("HomeWiFi", "s3cr3t&key", WifiSecurity::Wpa3Sae, WifiCipher::Aes);
        assert!(wpa3.contains("<authentication>WPA3SAE</authentication>"));
        assert!(wpa3.contains("<encryption>AES</encryption>"));
        assert!(wpa3.contains("<transitionMode xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v4\">true</transitionMode>"));
        // WPA3SAE enforces PMF natively in WLAN_profile_v1; an unnamespaced <PMF> tag triggers ERROR_BAD_PROFILE (1206).
        assert!(!wpa3.contains("<PMF>"));
        assert!(wpa3.contains("<keyMaterial>s3cr3t&amp;key</keyMaterial>"));
        assert!(wpa3.contains("<connectionMode>auto</connectionMode>"));
        assert!(!wpa3.contains("WPA2PSK"));

        let wpa2 = profile("OfficeGuest", "pass1234", WifiSecurity::Wpa2Psk, WifiCipher::Aes);
        assert!(wpa2.contains("<authentication>WPA2PSK</authentication>"));
        assert!(wpa2.contains("<encryption>AES</encryption>"));
        assert!(wpa2.contains("<keyMaterial>pass1234</keyMaterial>"));
        assert!(wpa2.contains("<connectionMode>auto</connectionMode>"));
        assert!(!wpa2.contains("<PMF>"));

        let wpa_tkip = profile("LegacyRouter", "oldpass", WifiSecurity::WpaPsk, WifiCipher::Tkip);
        assert!(wpa_tkip.contains("<authentication>WPAPSK</authentication>"));
        assert!(wpa_tkip.contains("<encryption>TKIP</encryption>"));
        assert!(wpa_tkip.contains("<keyMaterial>oldpass</keyMaterial>"));
        assert!(wpa_tkip.contains("<connectionMode>auto</connectionMode>"));

        let wpa_aes = profile("LegacyAes", "oldpass", WifiSecurity::WpaPsk, WifiCipher::Aes);
        assert!(wpa_aes.contains("<authentication>WPAPSK</authentication>"));
        assert!(wpa_aes.contains("<encryption>AES</encryption>"));

        let owe = profile("CafeEnhancedOpen", "", WifiSecurity::Owe, WifiCipher::Aes);
        assert!(owe.contains("<authentication>OWE</authentication>"));
        assert!(owe.contains("<encryption>AES</encryption>"));
        assert!(!owe.contains("sharedKey"));
        assert!(owe.contains("<connectionMode>manual</connectionMode>"));

        let open = profile("AirportFree", "", WifiSecurity::Open, WifiCipher::None);
        assert!(open.contains("<authentication>open</authentication>"));
        assert!(open.contains("<encryption>none</encryption>"));
        assert!(!open.contains("sharedKey"));
        assert!(open.contains("<connectionMode>manual</connectionMode>"));
    }

    #[test]
    fn wlan_set_profile_errors_are_propagated() {
        assert_eq!(check_wlan_set_profile(ERROR_SUCCESS.0, 0, false), Ok(()));
        assert_eq!(check_wlan_set_profile(ERROR_BAD_PROFILE.0, 0x0008_0001, false), Err(WlanProfileError { code: ERROR_BAD_PROFILE.0, reason: 0x0008_0001 }));
        assert_eq!(check_wlan_set_profile(ERROR_BAD_PROFILE.0, 0x0008_0001, true), Err(WlanProfileError { code: ERROR_BAD_PROFILE.0, reason: 0x0008_0001 }));
        assert_eq!(check_wlan_set_profile(ERROR_ALREADY_EXISTS.0, 0, true), Ok(()));
        assert_eq!(check_wlan_set_profile(ERROR_ALREADY_EXISTS.0, 0, false), Err(WlanProfileError { code: ERROR_ALREADY_EXISTS.0, reason: 0 }));
    }

    #[test]
    fn wlan_security_detection_maps_enterprise_and_personal_modes() {
        assert_eq!(WifiSecurity::from_wlan(true, DOT11_AUTH_ALGO_WPA3_SAE), WifiSecurity::Wpa3Sae);
        assert_eq!(WifiSecurity::from_wlan(true, DOT11_AUTH_ALGO_RSNA_PSK), WifiSecurity::Wpa2Psk);
        assert_eq!(WifiSecurity::from_wlan(true, DOT11_AUTH_ALGO_WPA_PSK), WifiSecurity::WpaPsk);
        assert_eq!(WifiSecurity::from_wlan(true, DOT11_AUTH_ALGO_OWE), WifiSecurity::Owe);
        assert_eq!(WifiSecurity::from_wlan(false, DOT11_AUTH_ALGO_80211_OPEN), WifiSecurity::Open);

        for ent in [DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_ENT_192, DOT11_AUTH_ALGO_WPA] {
            let sec = WifiSecurity::from_wlan(true, ent);
            assert_eq!(sec, WifiSecurity::Enterprise);
            assert!(sec.is_enterprise());
            assert!(!sec.needs_password());
        }
    }

    #[test]
    fn bluetooth_address_and_cod_helpers() {
        assert_eq!(parse_bt_address("aa:bb:cc:dd:ee:ff"), Some(0xAABB_CCDD_EEFF));
        assert_eq!(parse_bt_address("01-02-03-04-05-06"), Some(0x0102_0304_0506));
        assert_eq!(parse_bt_address("not-a-mac"), None);

        // Audio/Video major device class (0x04 << 8)
        assert!(is_classic_audio_cod(0x240404));
        // Peripheral HID keyboard (major device class 0x05 << 8, no audio service bit)
        assert!(!is_classic_audio_cod(0x002540));
    }

    #[test]
    fn classic_battery_matches_by_identity_not_name_prefix() {
        let mut devices = vec![
            Bluetooth {
                id: "dev1".into(),
                ble_id: None,
                name: "AirPods".into(),
                address: "11:22:33:44:55:66".into(),
                container_id: "{11111111-1111-1111-1111-111111111111}".into(),
                transport: BluetoothTransport::ClassicAudio,
                connected: true,
                battery: None,
            },
            Bluetooth {
                id: "dev2".into(),
                ble_id: None,
                name: "AirPods Pro".into(),
                address: "AA:BB:CC:DD:EE:FF".into(),
                container_id: "{22222222-2222-2222-2222-222222222222}".into(),
                transport: BluetoothTransport::ClassicAudio,
                connected: true,
                battery: None,
            },
        ];
        let entries = vec![
            ClassicBatteryEntry { container_id: "{22222222-2222-2222-2222-222222222222}".into(), address: String::new(), instance_id: "BTHENUM\\DEV_AABBCCDDEEFF".into(), level: 65 },
            ClassicBatteryEntry {
                container_id: String::new(),
                address: String::new(),
                instance_id: "BTHENUM\\{0000111E-0000-1000-8000-00805F9B34FB}\\7&1234&0&112233445566_C00000000".into(),
                level: 90,
            },
        ];
        apply_classic_batteries(&mut devices, &entries);
        assert_eq!(devices[0].battery, Some(90));
        assert_eq!(devices[1].battery, Some(65));
    }
}
