//! 使用 Linux 字符设备和 sysfs 对应 SDL 手柄，保留实体接口的身份。

use std::fs;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use padnorm_sdl::Interface;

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

pub fn same_path(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    // 临时授权撤回后 SDL 可能只能看到 evdev。只合并能复核为同一个 HID 实例的两种接口。
    let cross_interface =
        |a: &str, b: &str| a.starts_with("linux:evdev:") && b.starts_with("linux:hidraw:");
    if !cross_interface(left, right) && !cross_interface(right, left) {
        return false;
    }
    let (Ok(a), Ok(b)) = (DeviceNode::find(left), DeviceNode::find(right)) else {
        return false;
    };
    a.hid().is_some_and(|hid| b.hid() == Some(hid))
}

pub fn arrival_timestamp() -> u64 {
    timestamp(SystemTime::now())
}

pub fn open() -> io::Result<padnorm_sdl::Gamepads> {
    padnorm_sdl::Gamepads::open(Devices)
}

struct Devices;
impl padnorm_sdl::Discovery for Devices {
    fn resolve(&self, path: &str) -> Interface {
        let Some(node) = DeviceNode::from_path(Path::new(path)) else {
            return Interface::Unknown;
        };
        if node.is_virtual() {
            return Interface::Virtual;
        }
        let Some((id, usb, name)) = node.identity() else {
            return Interface::Unknown;
        };
        let arrival = fs::metadata(&node.path)
            .and_then(|metadata| metadata.created().or_else(|_| metadata.modified()))
            .map_or(0, timestamp);
        let product = usb
            .and_then(Path::parent)
            .and_then(|usb| read_sysfs(&usb.join("product")))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        Interface::Physical {
            id,
            name: product.or_else(|| (!name.is_empty()).then_some(name)),
            arrival,
            wireless: usb.is_none(),
        }
    }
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

    pub(crate) fn hid(&self) -> Option<&Path> {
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

    fn identity(&self) -> Option<(String, Option<&Path>, String)> {
        let (locator, usb) = if let Some(address) = self.bluetooth() {
            let hid = self.hid()?;
            let product = property(hid, "HID_ID")?;
            (format!("bluetooth/{address}/{product}"), None)
        } else {
            let interface = self.usb()?;
            let product = property(interface, "PRODUCT")?;
            (
                format!(
                    "usb/{}/{product}",
                    interface.strip_prefix("/sys/devices").ok()?.to_str()?
                ),
                Some(interface),
            )
        };
        let source = self.source.name();
        let name = match self.source {
            Source::Evdev => read_sysfs(&self.sysfs.parent()?.join("name"))?
                .trim()
                .to_owned(),
            Source::Hidraw => property(self.hid()?, "HID_NAME")?,
        };
        Some((format!("linux:{source}:{locator}:{name}"), usb, name))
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
                        .is_some_and(|(candidate, ..)| candidate == id)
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

    /// 一个 HID 实例至多对应一个 hidraw 节点，编号与 evdev 无关。
    pub(crate) fn hidraw_path(&self) -> io::Result<Option<PathBuf>> {
        if !self.is_evdev() {
            return Ok(Some(self.path.clone()));
        }
        let Some(hid) = self.hid() else {
            return Ok(None);
        };
        let entries = match fs::read_dir(hid.join("hidraw")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        for entry in entries {
            let path = Path::new(Source::Hidraw.entries()).join(entry?.file_name());
            if Source::Hidraw.owns(&path) {
                return Ok(Some(path));
            }
        }
        Ok(None)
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
                && let Ok(node) = entry.path().canonicalize()
                && node.starts_with(origin)
                && (path == self.path || !node.parent().is_some_and(motion_only))
            {
                paths.push(path);
            }
        }
        paths.sort_unstable();
        Ok(paths)
    }
}

// 同一 HID 下的独立体感节点可能没有手柄的访问权限。保留带按键或属性不明的接口。
fn motion_only(input: &Path) -> bool {
    read_sysfs(&input.join("properties"))
        .and_then(|bits| u32::from_str_radix(bits.trim(), 16).ok())
        .is_some_and(|bits| bits & (1 << libc::INPUT_PROP_ACCELEROMETER) != 0)
        && read_sysfs(&input.join("capabilities/key")).is_some_and(|keys| keys.trim() == "0")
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
