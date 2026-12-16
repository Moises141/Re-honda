//! SAE J2534-1 (v04.04) PassThru backend.
//!
//! Adapted from the earlier `honda-reflash` binding. Uses **PROTOCOL_CAN** (raw
//! frames) so Re:Honda’s software ISO-TP layer can run on cheap adapters with
//! incomplete ISO15765 support.
//!
//! Load path: `J2534Transport::open_adapter(path_or_name)`.

use crate::{CanFilter, CanFrame, CanTransport, ChannelConfig, Result, TransportError};
use libloading::Library;
use std::ffi::{c_char, c_long, c_ulong, c_void, CStr};
use std::path::{Path, PathBuf};
use std::ptr;

// --- J2534 constants ---

const PROTOCOL_CAN: c_ulong = 5;
const CONNECT_CAN_29BIT_ID: c_ulong = 0x0000_0100;
const CAN_29BIT_ID: c_ulong = 0x0000_0100;
const TX_CAN_29BIT_ID: c_ulong = 0x0000_0100;
const RX_STATUS_TX_MSG_TYPE: c_ulong = 0x0000_0001;
const RX_STATUS_BREAK: c_ulong = 0x0000_0004;
const RX_STATUS_TX_INDICATION: c_ulong = 0x0000_0008;
const PASS_FILTER: c_ulong = 1;
const IOCTL_SET_CONFIG: c_ulong = 0x02;
const PARAM_DATA_RATE: c_ulong = 0x01;
const PARAM_LOOPBACK: c_ulong = 0x03;
const VOLTAGE_OFF: c_ulong = 0xFFFF_FFFF;
const PROGRAMMING_PIN: c_ulong = 12;
const PROGRAMMING_MV: c_ulong = 12_000;

const MAX_DATA: usize = 4128;
const STATUS_NOERROR: c_long = 0x00;
const ERR_TIMEOUT: c_long = 0x09;
const ERR_BUFFER_EMPTY: c_long = 0x10;

pub fn status_name(code: i64) -> &'static str {
    match code {
        0x00 => "STATUS_NOERROR",
        0x01 => "ERR_NOT_SUPPORTED",
        0x02 => "ERR_INVALID_CHANNEL_ID",
        0x03 => "ERR_INVALID_PROTOCOL_ID",
        0x04 => "ERR_NULL_PARAMETER",
        0x05 => "ERR_INVALID_IOCTL_VALUE",
        0x06 => "ERR_INVALID_FLAGS",
        0x07 => "ERR_FAILED",
        0x08 => "ERR_DEVICE_NOT_CONNECTED",
        0x09 => "ERR_TIMEOUT",
        0x0A => "ERR_INVALID_MSG",
        0x0B => "ERR_INVALID_TIME_INTERVAL",
        0x0C => "ERR_EXCEEDED_LIMIT",
        0x0D => "ERR_INVALID_MSG_ID",
        0x0E => "ERR_DEVICE_IN_USE",
        0x0F => "ERR_INVALID_IOCTL_ID",
        0x10 => "ERR_BUFFER_EMPTY",
        0x11 => "ERR_BUFFER_FULL",
        0x12 => "ERR_BUFFER_OVERFLOW",
        0x13 => "ERR_PIN_INVALID",
        0x14 => "ERR_CHANNEL_IN_USE",
        0x15 => "ERR_MSG_PROTOCOL_ID",
        0x16 => "ERR_INVALID_FILTER_ID",
        0x17 => "ERR_NO_FLOW_CONTROL",
        0x18 => "ERR_NOT_UNIQUE",
        0x19 => "ERR_INVALID_BAUDRATE",
        0x1A => "ERR_INVALID_DEVICE_ID",
        _ => "ERR_UNKNOWN",
    }
}

#[repr(C)]
struct PassThruMsg {
    protocol_id: c_ulong,
    rx_status: c_ulong,
    tx_flags: c_ulong,
    timestamp: c_ulong,
    data_size: c_ulong,
    extra_data_index: c_ulong,
    data: [u8; MAX_DATA],
}

impl PassThruMsg {
    fn zeroed() -> Self {
        Self {
            protocol_id: 0,
            rx_status: 0,
            tx_flags: 0,
            timestamp: 0,
            data_size: 0,
            extra_data_index: 0,
            data: [0; MAX_DATA],
        }
    }

    fn can_tx(id: u32, payload: &[u8], extended: bool) -> std::result::Result<Self, String> {
        if payload.len() > 8 {
            return Err(format!("CAN payload {} > 8", payload.len()));
        }
        let mut m = Self::zeroed();
        m.protocol_id = PROTOCOL_CAN;
        m.tx_flags = if extended { TX_CAN_29BIT_ID as _ } else { 0 };
        // J2534 CAN: first 4 bytes = CAN ID (big-endian), then data
        m.data[0] = ((id >> 24) & 0xFF) as u8;
        m.data[1] = ((id >> 16) & 0xFF) as u8;
        m.data[2] = ((id >> 8) & 0xFF) as u8;
        m.data[3] = (id & 0xFF) as u8;
        m.data[4..4 + payload.len()].copy_from_slice(payload);
        m.data_size = (4 + payload.len()) as c_ulong;
        Ok(m)
    }

    /// Decode a received `PassThruMsg`, skipping TX echoes, break markers, and short/SOM frames.
    fn decode_rx(&self, default_extended: bool) -> Option<CanFrame> {
        if (self.rx_status
            & (RX_STATUS_TX_MSG_TYPE | RX_STATUS_BREAK | RX_STATUS_TX_INDICATION))
            != 0
        {
            return None;
        }
        let size = (self.data_size as usize).min(MAX_DATA);
        if size < 4 {
            return None;
        }
        let id = u32::from_be_bytes([self.data[0], self.data[1], self.data[2], self.data[3]]);
        let data = self.data[4..size].to_vec();
        let is_extended =
            (self.rx_status & CAN_29BIT_ID) != 0 || id > 0x7FF || default_extended;
        Some(CanFrame {
            id,
            data,
            is_extended,
        })
    }
}

#[repr(C)]
struct SConfig {
    parameter: c_ulong,
    value: c_ulong,
}

#[repr(C)]
struct SConfigList {
    num_params: c_ulong,
    config_ptr: *mut SConfig,
}

type OpenFn = unsafe extern "system" fn(*const c_void, *mut c_ulong) -> c_long;
type CloseFn = unsafe extern "system" fn(c_ulong) -> c_long;
type ConnectFn =
    unsafe extern "system" fn(c_ulong, c_ulong, c_ulong, c_ulong, *mut c_ulong) -> c_long;
type DisconnectFn = unsafe extern "system" fn(c_ulong) -> c_long;
type ReadMsgsFn =
    unsafe extern "system" fn(c_ulong, *mut PassThruMsg, *mut c_ulong, c_ulong) -> c_long;
type WriteMsgsFn =
    unsafe extern "system" fn(c_ulong, *mut PassThruMsg, *mut c_ulong, c_ulong) -> c_long;
type StartFilterFn = unsafe extern "system" fn(
    c_ulong,
    c_ulong,
    *const PassThruMsg,
    *const PassThruMsg,
    *const PassThruMsg,
    *mut c_ulong,
) -> c_long;
type StopFilterFn = unsafe extern "system" fn(c_ulong, c_ulong) -> c_long;
type SetVoltageFn = unsafe extern "system" fn(c_ulong, c_ulong, c_ulong) -> c_long;
type IoctlFn = unsafe extern "system" fn(c_ulong, c_ulong, *mut c_void, *mut c_void) -> c_long;
type LastErrorFn = unsafe extern "system" fn(*mut c_char) -> c_long;

struct Fns {
    open: OpenFn,
    close: CloseFn,
    connect: ConnectFn,
    disconnect: DisconnectFn,
    read_msgs: ReadMsgsFn,
    write_msgs: WriteMsgsFn,
    start_filter: StartFilterFn,
    stop_filter: StopFilterFn,
    set_voltage: SetVoltageFn,
    ioctl: IoctlFn,
    last_error: Option<LastErrorFn>,
}

/// Loaded PassThru library.
pub struct Api {
    f: Fns,
    _lib: Library,
}

impl Api {
    pub fn load(path: &Path) -> Result<Self> {
        let lib = unsafe { Library::new(path) }.map_err(|e| {
            TransportError::Adapter(format!(
                "could not load '{}': {e} (32-bit drivers need a 32-bit build)",
                path.display()
            ))
        })?;

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let s: libloading::Symbol<$ty> =
                    unsafe { lib.get(concat!($name, "\0").as_bytes()) }.map_err(|e| {
                        TransportError::Adapter(format!("library lacks {}: {e}", $name))
                    })?;
                *s
            }};
        }

        let f = Fns {
            open: sym!("PassThruOpen", OpenFn),
            close: sym!("PassThruClose", CloseFn),
            connect: sym!("PassThruConnect", ConnectFn),
            disconnect: sym!("PassThruDisconnect", DisconnectFn),
            read_msgs: sym!("PassThruReadMsgs", ReadMsgsFn),
            write_msgs: sym!("PassThruWriteMsgs", WriteMsgsFn),
            start_filter: sym!("PassThruStartMsgFilter", StartFilterFn),
            stop_filter: sym!("PassThruStopMsgFilter", StopFilterFn),
            set_voltage: sym!("PassThruSetProgrammingVoltage", SetVoltageFn),
            ioctl: sym!("PassThruIoctl", IoctlFn),
            last_error: unsafe { lib.get::<LastErrorFn>(b"PassThruGetLastError\0") }
                .ok()
                .map(|s| *s),
        };
        Ok(Api { f, _lib: lib })
    }

    fn last_error_text(&self) -> Option<String> {
        let f = self.f.last_error?;
        let mut buf = [0 as c_char; 256];
        let rc = unsafe { f(buf.as_mut_ptr()) };
        if rc != STATUS_NOERROR {
            return None;
        }
        let s = unsafe { CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn check(&self, rc: c_long, ctx: &str) -> Result<()> {
        if rc == STATUS_NOERROR {
            return Ok(());
        }
        let name = status_name(rc as i64);
        let detail = self.last_error_text();
        let msg = match detail {
            Some(d) => format!("{ctx}: {name} ({rc}) — {d}"),
            None => format!("{ctx}: {name} ({rc})"),
        };
        Err(TransportError::Adapter(msg))
    }

    pub fn open_device(&self) -> Result<Device<'_>> {
        let mut id: c_ulong = 0;
        let rc = unsafe { (self.f.open)(ptr::null(), &mut id) };
        self.check(rc, "PassThruOpen")?;
        Ok(Device { api: self, id })
    }
}

/// Opened PassThru device.
pub struct Device<'a> {
    api: &'a Api,
    id: c_ulong,
}

impl<'a> Device<'a> {
    pub fn connect_can_29bit(&self, baud: u32) -> Result<Channel<'_>> {
        let mut ch: c_ulong = 0;
        let rc = unsafe {
            (self.api.f.connect)(
                self.id,
                PROTOCOL_CAN,
                CONNECT_CAN_29BIT_ID,
                baud as c_ulong,
                &mut ch,
            )
        };
        self.api.check(rc, "PassThruConnect(CAN 29-bit)")?;
        Ok(Channel {
            api: self.api,
            device_id: self.id,
            channel_id: ch,
            filter_id: None,
            extended: true,
        })
    }

    pub fn set_programming_voltage(&self, enable: bool) -> Result<()> {
        let v = if enable { PROGRAMMING_MV } else { VOLTAGE_OFF };
        let rc = unsafe { (self.api.f.set_voltage)(self.id, PROGRAMMING_PIN, v) };
        self.api
            .check(rc, "PassThruSetProgrammingVoltage")
    }
}

impl Drop for Device<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.api.f.close)(self.id);
        }
    }
}

/// Connected CAN channel.
pub struct Channel<'a> {
    api: &'a Api,
    device_id: c_ulong,
    channel_id: c_ulong,
    filter_id: Option<c_ulong>,
    extended: bool,
}

impl Channel<'_> {
    pub fn set_config(&self, params: &[(u32, u32)]) -> Result<()> {
        let mut list: Vec<SConfig> = params
            .iter()
            .map(|&(p, v)| SConfig {
                parameter: p as c_ulong,
                value: v as c_ulong,
            })
            .collect();
        let mut hdr = SConfigList {
            num_params: list.len() as c_ulong,
            config_ptr: list.as_mut_ptr(),
        };
        let rc = unsafe {
            (self.api.f.ioctl)(
                self.channel_id,
                IOCTL_SET_CONFIG,
                &mut hdr as *mut SConfigList as *mut c_void,
                ptr::null_mut(),
            )
        };
        self.api.check(rc, "PassThruIoctl(SET_CONFIG)")
    }

    pub fn start_pass_filter(&mut self, id: u32, mask: u32) -> Result<()> {
        if let Some(fid) = self.filter_id.take() {
            let _ = unsafe { (self.api.f.stop_filter)(self.channel_id, fid) };
        }
        let flags = if self.extended { TX_CAN_29BIT_ID } else { 0 };
        let mut mask_msg = PassThruMsg::can_tx(mask, &[], self.extended)
            .map_err(TransportError::Adapter)?;
        mask_msg.tx_flags = flags as c_ulong;
        let mut pattern = PassThruMsg::can_tx(id, &[], self.extended)
            .map_err(TransportError::Adapter)?;
        pattern.tx_flags = flags as c_ulong;

        let mut fid: c_ulong = 0;
        let rc = unsafe {
            (self.api.f.start_filter)(
                self.channel_id,
                PASS_FILTER,
                &mask_msg,
                &pattern,
                ptr::null(),
                &mut fid,
            )
        };
        self.api.check(rc, "PassThruStartMsgFilter")?;
        self.filter_id = Some(fid);
        Ok(())
    }

    pub fn write_frame(&self, frame: &CanFrame, timeout_ms: u32) -> Result<()> {
        let mut msg = PassThruMsg::can_tx(frame.id, &frame.data, frame.is_extended)
            .map_err(TransportError::Adapter)?;
        let mut n: c_ulong = 1;
        let rc = unsafe {
            (self.api.f.write_msgs)(self.channel_id, &mut msg, &mut n, timeout_ms as c_ulong)
        };
        self.api.check(rc, "PassThruWriteMsgs")
    }

    pub fn read_frames(&self, max: usize, timeout_ms: u32) -> Result<Vec<CanFrame>> {
        let max = max.clamp(1, 32);
        let mut buf: Vec<PassThruMsg> =
            std::iter::repeat_with(PassThruMsg::zeroed).take(max).collect();
        let mut n: c_ulong = max as c_ulong;
        let rc = unsafe {
            (self.api.f.read_msgs)(self.channel_id, buf.as_mut_ptr(), &mut n, timeout_ms as c_ulong)
        };
        if rc != STATUS_NOERROR && rc != ERR_TIMEOUT && rc != ERR_BUFFER_EMPTY {
            return Err(TransportError::Adapter(format!(
                "PassThruReadMsgs: {} ({rc})",
                status_name(rc as i64)
            )));
        }
        let got = (n as usize).min(max);
        let mut out = Vec::with_capacity(got);
        for m in &buf[..got] {
            if let Some(frame) = m.decode_rx(self.extended) {
                out.push(frame);
            }
        }
        Ok(out)
    }
}

impl Drop for Channel<'_> {
    fn drop(&mut self) {
        if let Some(fid) = self.filter_id.take() {
            unsafe {
                (self.api.f.stop_filter)(self.channel_id, fid);
            }
        }
        unsafe {
            (self.api.f.disconnect)(self.channel_id);
        }
        let _ = self.device_id;
    }
}

/// Discovered adapter entry.
#[derive(Debug, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub vendor: String,
    pub path: PathBuf,
}

/// Parse `reg query` style output (Windows PassThruSupport.04.04).
pub fn parse_reg_query(output: &str) -> Vec<AdapterInfo> {
    let mut out = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_vendor = String::new();
    let mut current_dll: Option<PathBuf> = None;

    let flush = |out: &mut Vec<AdapterInfo>,
                 name: &mut Option<String>,
                 vendor: &mut String,
                 dll: &mut Option<PathBuf>| {
        if let Some(path) = dll.take() {
            let n = name.take().unwrap_or_else(|| path.display().to_string());
            out.push(AdapterInfo {
                name: n,
                vendor: std::mem::take(vendor),
                path,
            });
        } else {
            *name = None;
            vendor.clear();
        }
    };

    for line in output.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("HKEY_") {
            flush(
                &mut out,
                &mut current_name,
                &mut current_vendor,
                &mut current_dll,
            );
            continue;
        }
        // REG_SZ lines: "Name    REG_SZ    value"
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() >= 3 && parts[1].starts_with("REG_") {
            let key = parts[0];
            let value = parts[2..].join(" ");
            match key {
                "Name" => current_name = Some(value),
                "Vendor" => current_vendor = value,
                "FunctionLibrary" => current_dll = Some(PathBuf::from(value)),
                _ => {}
            }
        }
    }
    flush(
        &mut out,
        &mut current_name,
        &mut current_vendor,
        &mut current_dll,
    );
    out
}

pub fn list_adapters() -> Vec<AdapterInfo> {
    #[cfg(windows)]
    {
        use std::process::Command;
        let keys = [
            r"HKLM\SOFTWARE\PassThruSupport.04.04",
            r"HKLM\SOFTWARE\WOW6432Node\PassThruSupport.04.04",
        ];
        let mut all = Vec::new();
        for key in keys {
            if let Ok(out) = Command::new("reg")
                .args(["query", key, "/s"])
                .output()
            {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    all.extend(parse_reg_query(&text));
                }
            }
        }
        // de-dupe by path
        let mut seen = std::collections::HashSet::new();
        all.retain(|a| seen.insert(a.path.clone()));
        all
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn resolve_adapter(spec: &str) -> std::result::Result<PathBuf, String> {
    if spec.is_empty() {
        return list_adapters()
            .into_iter()
            .next()
            .map(|a| a.path)
            .ok_or_else(|| {
                "no J2534 adapters found — pass a DLL path with --adapter".into()
            });
    }
    let p = PathBuf::from(spec);
    if p.exists() {
        return Ok(p);
    }
    let lower = spec.to_ascii_lowercase();
    let matches: Vec<_> = list_adapters()
        .into_iter()
        .filter(|a| a.name.to_ascii_lowercase().contains(&lower))
        .collect();
    match matches.len() {
        1 => Ok(matches[0].path.clone()),
        0 => Err(format!(
            "adapter '{spec}' not found — use `re-honda adapters` or a full library path"
        )),
        _ => Err(format!(
            "adapter '{spec}' is ambiguous: {}",
            matches
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// High-level `CanTransport` backed by a loaded PassThru library.
///
/// Owns the `Api` and keeps device/channel ids after `open`.
pub struct J2534Transport {
    api: Option<Api>,
    library_path: Option<PathBuf>,
    /// Device + channel kept as raw ids with api lifetime tied to `api` field.
    device_id: Option<c_ulong>,
    channel_id: Option<c_ulong>,
    filter_id: Option<c_ulong>,
    extended: bool,
    open: bool,
    default_timeout_ms: u32,
}

impl J2534Transport {
    pub fn new() -> Self {
        Self {
            api: None,
            library_path: None,
            device_id: None,
            channel_id: None,
            filter_id: None,
            extended: true,
            open: false,
            default_timeout_ms: 100,
        }
    }

    /// Load library symbols without connecting.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let api = Api::load(&path)?;
        Ok(Self {
            api: Some(api),
            library_path: Some(path),
            device_id: None,
            channel_id: None,
            filter_id: None,
            extended: true,
            open: false,
            default_timeout_ms: 100,
        })
    }

    /// Resolve adapter name/path, load, and return a transport ready for `open`.
    pub fn open_adapter(spec: &str) -> Result<Self> {
        let path = resolve_adapter(spec).map_err(TransportError::Adapter)?;
        Self::load(path)
    }

    pub fn library_path(&self) -> Option<&Path> {
        self.library_path.as_deref()
    }

    fn api(&self) -> Result<&Api> {
        self.api
            .as_ref()
            .ok_or_else(|| TransportError::Adapter("no J2534 library loaded".into()))
    }

    fn shutdown_channel(&mut self) {
        if let (Some(api), Some(ch)) = (self.api.as_ref(), self.channel_id.take()) {
            if let Some(fid) = self.filter_id.take() {
                unsafe {
                    (api.f.stop_filter)(ch, fid);
                }
            }
            unsafe {
                (api.f.disconnect)(ch);
            }
        }
        if let (Some(api), Some(dev)) = (self.api.as_ref(), self.device_id.take()) {
            unsafe {
                (api.f.close)(dev);
            }
        }
        self.open = false;
    }
}

impl Default for J2534Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for J2534Transport {
    fn drop(&mut self) {
        self.shutdown_channel();
    }
}

impl CanTransport for J2534Transport {
    fn open(&mut self, config: &ChannelConfig) -> Result<()> {
        self.shutdown_channel();
        let baud = config.baud_rate;
        self.extended = config.extended_id;

        let api = self.api.as_ref().ok_or_else(|| {
            TransportError::Adapter("load a library first (J2534Transport::load)".into())
        })?;

        let mut dev_id: c_ulong = 0;
        let rc = unsafe { (api.f.open)(ptr::null(), &mut dev_id) };
        api.check(rc, "PassThruOpen")?;

        let flags = if config.extended_id {
            CONNECT_CAN_29BIT_ID
        } else {
            0
        };
        let mut ch_id: c_ulong = 0;
        let rc = unsafe {
            (api.f.connect)(dev_id, PROTOCOL_CAN, flags, baud as c_ulong, &mut ch_id)
        };
        if let Err(e) = api.check(rc, "PassThruConnect") {
            unsafe {
                (api.f.close)(dev_id);
            }
            return Err(e);
        }

        // Data rate + loopback off (loopback on confuses some stacks)
        let mut list = [
            SConfig {
                parameter: PARAM_DATA_RATE,
                value: baud as c_ulong,
            },
            SConfig {
                parameter: PARAM_LOOPBACK,
                value: 0,
            },
        ];
        let mut hdr = SConfigList {
            num_params: 2,
            config_ptr: list.as_mut_ptr(),
        };
        let rc = unsafe {
            (api.f.ioctl)(
                ch_id,
                IOCTL_SET_CONFIG,
                &mut hdr as *mut SConfigList as *mut c_void,
                ptr::null_mut(),
            )
        };
        let _ = api.check(rc, "PassThruIoctl(SET_CONFIG)");

        // Broad pass filter for 29-bit diagnostic traffic if IDs provided
        if let (Some(tx), Some(rx)) = (config.tx_id, config.rx_id) {
            let _ = (tx, rx); // filters set via set_filters by client if needed
        }

        self.device_id = Some(dev_id);
        self.channel_id = Some(ch_id);
        self.open = true;
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        self.shutdown_channel();
        Ok(())
    }

    fn send(&mut self, frame: &CanFrame) -> Result<()> {
        if !self.open {
            return Err(TransportError::NotConnected);
        }
        let api = self.api()?;
        let ch = self
            .channel_id
            .ok_or(TransportError::NotConnected)?;
        let mut msg = PassThruMsg::can_tx(frame.id, &frame.data, frame.is_extended)
            .map_err(TransportError::Adapter)?;
        let mut n: c_ulong = 1;
        let rc = unsafe {
            (api.f.write_msgs)(ch, &mut msg, &mut n, self.default_timeout_ms as c_ulong)
        };
        api.check(rc, "PassThruWriteMsgs")
    }

    fn receive(&mut self, timeout_ms: u32) -> Result<Option<CanFrame>> {
        use std::time::{Duration, Instant};

        if !self.open {
            return Err(TransportError::NotConnected);
        }
        let api = self.api()?;
        let ch = self
            .channel_id
            .ok_or(TransportError::NotConnected)?;

        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let mut first = true;
        loop {
            let now = Instant::now();
            if !first && now >= deadline {
                return Ok(None);
            }
            first = false;
            let rem_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;

            let mut buf = [PassThruMsg::zeroed()];
            let mut n: c_ulong = 1;
            let rc = unsafe { (api.f.read_msgs)(ch, buf.as_mut_ptr(), &mut n, rem_ms as c_ulong) };
            if rc != STATUS_NOERROR && rc != ERR_TIMEOUT && rc != ERR_BUFFER_EMPTY {
                return Err(TransportError::Adapter(format!(
                    "PassThruReadMsgs: {} ({rc})",
                    status_name(rc as i64)
                )));
            }
            if n == 0 {
                return Ok(None);
            }
            if let Some(frame) = buf[0].decode_rx(self.extended) {
                return Ok(Some(frame));
            }
            // Skipped TX echo / break / short frame — retry until deadline.
        }
    }

    fn set_filters(&mut self, filters: &[CanFilter]) -> Result<()> {
        if !self.open {
            return Err(TransportError::NotConnected);
        }
        let ch = self.channel_id.ok_or(TransportError::NotConnected)?;
        let prev_fid = self.filter_id.take();
        let api = self.api()?;
        if let Some(fid) = prev_fid {
            unsafe {
                (api.f.stop_filter)(ch, fid);
            }
        }
        let Some(f) = filters.first() else {
            return Ok(());
        };
        let mut mask = PassThruMsg::can_tx(f.mask, &[], f.is_extended)
            .map_err(TransportError::Adapter)?;
        let mut pattern = PassThruMsg::can_tx(f.id, &[], f.is_extended)
            .map_err(TransportError::Adapter)?;
        if f.is_extended {
            mask.tx_flags = TX_CAN_29BIT_ID as c_ulong;
            pattern.tx_flags = TX_CAN_29BIT_ID as c_ulong;
        }
        let mut fid: c_ulong = 0;
        let rc = unsafe {
            (api.f.start_filter)(
                ch,
                PASS_FILTER,
                &mask,
                &pattern,
                ptr::null(),
                &mut fid,
            )
        };
        api.check(rc, "PassThruStartMsgFilter")?;
        self.filter_id = Some(fid);
        Ok(())
    }

    fn clear_filters(&mut self) -> Result<()> {
        if let (Some(api), Some(ch), Some(fid)) = (
            self.api.as_ref(),
            self.channel_id,
            self.filter_id.take(),
        ) {
            let rc = unsafe { (api.f.stop_filter)(ch, fid) };
            let _ = api.check(rc, "PassThruStopMsgFilter");
        }
        Ok(())
    }

    fn read_battery_voltage(&mut self) -> Result<f32> {
        // Many adapters expose battery via IOCTL READ_VBATT (0x03). Optional.
        // Until we map every vendor, report not supported rather than a lie.
        Err(TransportError::Adapter(
            "READ_VBATT not implemented for this adapter path — measure with a multimeter on the bench"
                .into(),
        ))
    }

    fn set_programming_voltage(&mut self, enable: bool) -> Result<()> {
        let api = self.api()?;
        let dev = self
            .device_id
            .ok_or(TransportError::NotConnected)?;
        let v = if enable { PROGRAMMING_MV } else { VOLTAGE_OFF };
        let rc = unsafe { (api.f.set_voltage)(dev, PROGRAMMING_PIN, v) };
        api.check(rc, "PassThruSetProgrammingVoltage")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_names() {
        assert_eq!(status_name(0), "STATUS_NOERROR");
        assert_eq!(status_name(0x09), "ERR_TIMEOUT");
    }

    #[test]
    fn reg_query_parsing() {
        let sample = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node\\PassThruSupport.04.04\\Tactrix OpenPort 2.0\r\n\
    FunctionLibrary    REG_SZ    C:\\Program Files (x86)\\Tactrix\\op20pt32.dll\r\n\
    Name    REG_SZ    Tactrix Openport 2.0\r\n\
    Vendor    REG_SZ    Tactrix Inc.\r\n";
        let a = parse_reg_query(sample);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].name, "Tactrix Openport 2.0");
        assert!(a[0].path.to_string_lossy().contains("op20pt32.dll"));
    }

    #[test]
    fn load_missing_is_error() {
        assert!(Api::load(Path::new("/definitely/not/a/j2534.dll")).is_err());
    }

    #[test]
    fn can_tx_layout() {
        let m = PassThruMsg::can_tx(0x18DA10F1, &[0x02, 0x10, 0x03], true).unwrap();
        assert_eq!(m.data[0], 0x18);
        assert_eq!(m.data[3], 0xF1);
        assert_eq!(m.data_size, 7);
    }

    #[test]
    fn decode_rx_filters_tx_echo_and_short_frames() {
        let mut msg = PassThruMsg::can_tx(0x18DAF110, &[0x02, 0x50, 0x03], true).unwrap();
        msg.rx_status = RX_STATUS_TX_MSG_TYPE | CAN_29BIT_ID;
        assert!(msg.decode_rx(true).is_none());

        msg.rx_status = RX_STATUS_TX_INDICATION;
        assert!(msg.decode_rx(true).is_none());

        msg.rx_status = RX_STATUS_BREAK;
        assert!(msg.decode_rx(true).is_none());

        let mut som = PassThruMsg::zeroed();
        som.rx_status = 0x0000_0002; // START_OF_MESSAGE with 0 data
        assert!(som.decode_rx(true).is_none());
    }

    #[test]
    fn decode_rx_parses_extended_and_standard_frames() {
        let mut ext = PassThruMsg::can_tx(0x18DAF110, &[0x02, 0x50, 0x03], false).unwrap();
        ext.rx_status = CAN_29BIT_ID;
        let decoded_ext = ext.decode_rx(false).unwrap();
        assert!(decoded_ext.is_extended);
        assert_eq!(decoded_ext.id, 0x18DAF110);
        assert_eq!(decoded_ext.data, vec![0x02, 0x50, 0x03]);

        let mut std_msg = PassThruMsg::can_tx(0x7E8, &[0x03, 0x7F, 0x22, 0x31], false).unwrap();
        std_msg.rx_status = 0;
        let decoded_std = std_msg.decode_rx(false).unwrap();
        assert!(!decoded_std.is_extended);
        assert_eq!(decoded_std.id, 0x7E8);
        assert_eq!(decoded_std.data, vec![0x03, 0x7F, 0x22, 0x31]);
    }
}
