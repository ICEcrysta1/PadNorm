//! 使用 Linux 字符设备和 sysfs 对应 SDL 手柄，保留实体接口的身份。

use std::ffi::CStr;
use std::fs;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

#[derive(Debug)]
pub enum Error {
    InvalidIdentity,
    InvalidProperty,
    UnsupportedDevice,
    InvalidUsbPort,
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidIdentity => "实体手柄路径无效",
            Self::InvalidProperty => "Linux 手柄设备属性无效",
            Self::UnsupportedDevice => "无法定位手柄的 Linux 输入接口",
            Self::InvalidUsbPort => "手柄 USB 端口号无效",
        })
    }
}

impl std::error::Error for Error {}

// 保留内核 evdev 路径或独立的 hidraw 读取句柄，接管时可准确关联输入接口。
pub const SDL_HINTS: &[(&CStr, &CStr)] = &[
    (c"SDL_JOYSTICK_LINUX_CLASSIC", c"0"),
    (c"SDL_HIDAPI_LIBUSB", c"0"),
];

pub fn sdl_library() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("libSDL3.so.0"))
}

#[cfg(feature = "test-support")]
pub fn built_sdl_library() -> &'static Path {
    Path::new(env!("PADNORM_BUILT_SDL_LIBRARY"))
}

pub fn same_path(left: &str, right: &str) -> bool {
    left == right
}

pub fn controller_path(path: String) -> Option<String> {
    DeviceNode::from_path(Path::new(&path))?
        .identity()
        .map(|(id, _)| id)
}

pub const fn uses_xinput_slot(_: &str) -> bool {
    false
}

pub fn arrival_timestamp() -> u64 {
    timestamp(SystemTime::now())
}

pub fn bluetooth_disconnected(id: &str) -> bool {
    DeviceNode::find(id).is_err()
}

pub enum Interface {
    Physical { arrival: u64, wireless: bool },
    Virtual,
    Unknown,
}

pub fn physical_interface(path: &str) -> Interface {
    let Some(node) = DeviceNode::from_path(Path::new(path)) else {
        return Interface::Unknown;
    };
    if node.is_virtual() {
        return Interface::Virtual;
    }
    let Some((_, wireless)) = node.identity() else {
        return Interface::Unknown;
    };
    let arrival = fs::metadata(&node.path)
        .and_then(|metadata| metadata.created().or_else(|_| metadata.modified()))
        .map_or(0, timestamp);
    Interface::Physical { arrival, wireless }
}

fn timestamp(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
enum Source {
    Evdev,
    Hidraw,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Evdev => "evdev",
            Self::Hidraw => "hidraw",
        }
    }

    fn entries(self) -> &'static str {
        match self {
            Self::Evdev => "/dev/input",
            Self::Hidraw => "/dev",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Evdev => "event",
            Self::Hidraw => "hidraw",
        }
    }

    fn sysfs_class(self) -> &'static str {
        match self {
            Self::Evdev => "/sys/class/input",
            Self::Hidraw => "/sys/class/hidraw",
        }
    }

    fn owns(self, path: &Path) -> bool {
        path.parent() == Some(Path::new(self.entries()))
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.strip_prefix(self.prefix()).is_some_and(|suffix| {
                        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                    })
                })
    }
}

pub(crate) struct DeviceNode {
    pub(crate) path: PathBuf,
    sysfs: PathBuf,
    source: Source,
}

impl DeviceNode {
    fn from_path(path: &Path) -> Option<Self> {
        let path = path.canonicalize().ok()?;
        let source = [Source::Evdev, Source::Hidraw]
            .into_iter()
            .find(|source| source.owns(&path))?;
        if !fs::metadata(&path).ok()?.file_type().is_char_device() {
            return None;
        }
        let sysfs = Path::new(source.sysfs_class())
            .join(path.file_name()?)
            .canonicalize()
            .ok()?;
        Some(Self {
            path,
            sysfs,
            source,
        })
    }

    fn is_virtual(&self) -> bool {
        self.sysfs.ancestors().any(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == "vhci_hcd" || name.starts_with("vhci_hcd."))
        }) || (self.sysfs.starts_with("/sys/devices/virtual") && self.bluetooth().is_none())
    }

    fn hid(&self) -> Option<&Path> {
        self.sysfs
            .ancestors()
            .find(|path| property(path, "HID_ID").is_some())
    }

    fn usb(&self) -> Option<&Path> {
        self.sysfs
            .ancestors()
            .find(|path| property(path, "DEVTYPE").as_deref() == Some("usb_interface"))
    }

    fn bluetooth(&self) -> Option<String> {
        let hid = self.hid()?;
        let id = property(hid, "HID_ID")?;
        if !id.starts_with("0005:") {
            return None;
        }
        property(hid, "HID_UNIQ").filter(|value| !value.is_empty())
    }

    fn identity(&self) -> Option<(String, bool)> {
        let (locator, wireless) = if let Some(address) = self.bluetooth() {
            let hid = self.hid()?;
            let product = property(hid, "HID_ID")?;
            (format!("bluetooth/{address}/{product}"), true)
        } else {
            let interface = self.usb()?;
            let product = property(interface, "PRODUCT")?;
            (
                format!(
                    "usb/{}/{product}",
                    interface.strip_prefix("/sys/devices").ok()?.to_str()?
                ),
                false,
            )
        };
        let source = self.source.name();
        let name = match self.source {
            Source::Evdev => read_sysfs(&self.sysfs.parent()?.join("name"))?
                .trim()
                .to_owned(),
            Source::Hidraw => property(self.hid()?, "HID_NAME")?,
        };
        Some((format!("linux:{source}:{locator}:{name}"), wireless))
    }

    pub(crate) fn find(id: &str) -> io::Result<Self> {
        let source = match id
            .strip_prefix("linux:")
            .and_then(|id| id.split(':').next())
        {
            Some("evdev") => Source::Evdev,
            Some("hidraw") => Source::Hidraw,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    Error::InvalidIdentity,
                ));
            }
        };
        let mut matches = fs::read_dir(source.entries())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| source.owns(path))
            .filter_map(|path| Self::from_path(&path))
            .filter(|node| {
                !node.is_virtual()
                    && node
                        .identity()
                        .is_some_and(|(candidate, _)| candidate == id)
            });
        let node = matches.next().ok_or(io::ErrorKind::NotFound)?;
        if matches.next().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                Error::InvalidIdentity,
            ));
        }
        Ok(node)
    }

    pub(crate) fn is_evdev(&self) -> bool {
        matches!(self.source, Source::Evdev)
    }

    pub(crate) fn event_paths(&self) -> io::Result<Vec<PathBuf>> {
        let origin = self
            .hid()
            .or_else(|| self.usb())
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, Error::UnsupportedDevice))?;
        let mut paths = Vec::new();
        for entry in fs::read_dir(Source::Evdev.sysfs_class())? {
            let entry = entry?;
            let path = Path::new(Source::Evdev.entries()).join(entry.file_name());
            if Source::Evdev.owns(&path)
                && entry
                    .path()
                    .canonicalize()
                    .is_ok_and(|node| node.starts_with(origin))
            {
                paths.push(path);
            }
        }
        paths.sort_unstable();
        Ok(paths)
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "读取 Linux 内核设备属性，不处理配置文件"
)]
fn read_sysfs(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn property(path: &Path, name: &str) -> Option<String> {
    read_sysfs(&path.join("uevent"))?
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| (key == name).then(|| value.to_owned()))
}
