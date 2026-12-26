//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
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
    /// Toggle connection of a paired Bluetooth device by name / WinRT device id.
    BluetoothToggle(String, String, bool),
    Connect(String, Option<String>),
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

/// Toggle paired Bluetooth device services (Audio Sink / Hands-Free) via BluetoothApis.dll, falling back to WinRT device wake or Bluetooth settings.
fn toggle_bluetooth_device(id: &str, name: &str, connect: bool) {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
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
    type FindFirst = unsafe extern "system" fn(*const BtSearch, *mut BtDevInfo) -> HANDLE;
    type FindNext = unsafe extern "system" fn(HANDLE, *mut BtDevInfo) -> BOOL;
    type FindClose = unsafe extern "system" fn(HANDLE) -> BOOL;
    type SetSvc = unsafe extern "system" fn(HANDLE, *const BtDevInfo, *const GUID, u32) -> u32;

    let mut acted = false;
    unsafe {
        if let Ok(dll) = LoadLibraryW(w!("BluetoothApis.dll")) {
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
                        let dname = crate::util::text(&info.sz_name);
                        if dname.eq_ignore_ascii_case(name) {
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
    if !acted && connect && !id.is_empty() {
        let hid = HSTRING::from(id);
        if let Ok(op) = BluetoothDevice::FromIdAsync(&hid) {
            if let Ok(dev) = op.join() {
                let _ = dev.ConnectionStatus();
                acted = true;
            }
        }
    }
    if !acted {
        crate::util::open("ms-settings:bluetooth");
    }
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
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.ssid == w.ssid) {
                    Some(o) => {
                        o.signal = o.signal.max(w.signal);
                        o.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.secure |= w.secure;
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
    /// `true` when a new password is being tried.
    fn connect(&self, ssid: &str, password: Option<&str>) -> bool {
        let list = self.list().unwrap_or_default();
        // Gone since the list was shown.
        let Some(w) = list.iter().find(|w| w.ssid == ssid) else { return false };
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why);
        };
        let name = match password {
            Some(p) => {
                save(profile(ssid, p), true);
                ssid
            }
            None if w.known => &w.profile,
            None if !w.secure => {
                save(profile(ssid, ""), false);
                ssid
            }
            None => return false,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        unsafe { WlanConnect(self.handle, &self.interface, &c, None) };
        password.is_some()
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
fn profile(ssid: &str, password: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let security = if password.is_empty() {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>WPA2PSK</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password))
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let mode = if password.is_empty() { "manual" } else { "auto" };
    let s = esc(ssid);
    format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{security}</security></MSM></WLANProfile>")
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                Some(Bluetooth { id: d.Id().ok()?.to_string(), name: d.Name().ok()?.to_string(), connected: on, battery: None })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => o.connected |= d.connected,
            None => out.push(d),
        }
    }
    // Battery levels hang on a driver-level device with a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let v = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some((d.Name().ok()?.to_string(), v))
                })
                .collect())
        };
        for (name, v) in levels().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && name.starts_with(&d.name)) {
                d.battery = Some(v.min(100));
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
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
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            match cmd {
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::BluetoothToggle(id, name, on) => {
                    toggle_bluetooth_device(&id, &name, on);
                    later(&own, 1800, Cmd::Scan);
                }
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    if Wlan::open().is_some_and(|w| w.connect(&ssid, pw.as_deref())) {
                        later(&own, 1500, Cmd::Check(ssid, 10));
                    }
                    later(&own, 2500, Cmd::Scan);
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
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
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
    #[test]
    fn names_cannot_break_the_profile() {
        let p = super::profile("a<b>&\"c", "p&<w");
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w</keyMaterial>"));
        let open = super::profile("open", "");
        assert!(!open.contains("sharedKey") && open.contains(">manual<") && p.contains(">auto<"));
    }
}
