//! 通过 uinput 提交 Linux 原生键盘和鼠标事件。

use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::mem::MaybeUninit;
use std::os::fd::AsFd;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;

use rustix::net;

const UINPUT: u32 = b'U' as u32;
const UI_DEV_CREATE: libc::Ioctl = libc::_IO(UINPUT, 1);
const UI_DEV_SETUP: libc::Ioctl = libc::_IOW::<libc::uinput_setup>(UINPUT, 3);
const UI_SET_EVBIT: libc::Ioctl = libc::_IOW::<libc::c_int>(UINPUT, 100);
const UI_SET_KEYBIT: libc::Ioctl = libc::_IOW::<libc::c_int>(UINPUT, 101);
const UI_SET_RELBIT: libc::Ioctl = libc::_IOW::<libc::c_int>(UINPUT, 102);

const BUS_VIRTUAL: u16 = 0x06;
const EV_SYN: u16 = 0;
const SYN_REPORT: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;

// 应用键名对应 Linux input-event-codes.h 的物理键码。
const KEYS: &[(&str, u16)] = &[
    ("ControlLeft", 29),
    ("ControlRight", 97),
    ("ShiftLeft", 42),
    ("ShiftRight", 54),
    ("AltLeft", 56),
    ("AltRight", 100),
    ("MetaLeft", 125),
    ("MetaRight", 126),
    ("A", 30),
    ("B", 48),
    ("C", 46),
    ("D", 32),
    ("E", 18),
    ("F", 33),
    ("G", 34),
    ("H", 35),
    ("I", 23),
    ("J", 36),
    ("K", 37),
    ("L", 38),
    ("M", 50),
    ("N", 49),
    ("O", 24),
    ("P", 25),
    ("Q", 16),
    ("R", 19),
    ("S", 31),
    ("T", 20),
    ("U", 22),
    ("V", 47),
    ("W", 17),
    ("X", 45),
    ("Y", 21),
    ("Z", 44),
    ("Digit0", 11),
    ("Digit1", 2),
    ("Digit2", 3),
    ("Digit3", 4),
    ("Digit4", 5),
    ("Digit5", 6),
    ("Digit6", 7),
    ("Digit7", 8),
    ("Digit8", 9),
    ("Digit9", 10),
    ("Escape", 1),
    ("F1", 59),
    ("F2", 60),
    ("F3", 61),
    ("F4", 62),
    ("F5", 63),
    ("F6", 64),
    ("F7", 65),
    ("F8", 66),
    ("F9", 67),
    ("F10", 68),
    ("F11", 87),
    ("F12", 88),
    ("F13", 183),
    ("F14", 184),
    ("F15", 185),
    ("F16", 186),
    ("F17", 187),
    ("F18", 188),
    ("F19", 189),
    ("F20", 190),
    ("F21", 191),
    ("F22", 192),
    ("F23", 193),
    ("F24", 194),
    ("PrintScreen", 99),
    ("ScrollLock", 70),
    ("Pause", 119),
    ("Backquote", 41),
    ("Minus", 12),
    ("Equal", 13),
    ("Backspace", 14),
    ("Tab", 15),
    ("BracketLeft", 26),
    ("BracketRight", 27),
    ("Backslash", 43),
    ("CapsLock", 58),
    ("Semicolon", 39),
    ("Quote", 40),
    ("Enter", 28),
    ("Comma", 51),
    ("Period", 52),
    ("Slash", 53),
    ("Space", 57),
    ("ContextMenu", 127),
    ("Insert", 110),
    ("Delete", 111),
    ("Home", 102),
    ("End", 107),
    ("PageUp", 104),
    ("PageDown", 109),
    ("ArrowUp", 103),
    ("ArrowDown", 108),
    ("ArrowLeft", 105),
    ("ArrowRight", 106),
    ("NumLock", 69),
    ("Numpad0", 82),
    ("Numpad1", 79),
    ("Numpad2", 80),
    ("Numpad3", 81),
    ("Numpad4", 75),
    ("Numpad5", 76),
    ("Numpad6", 77),
    ("Numpad7", 71),
    ("Numpad8", 72),
    ("Numpad9", 73),
    ("NumpadDivide", 98),
    ("NumpadMultiply", 55),
    ("NumpadSubtract", 74),
    ("NumpadAdd", 78),
    ("NumpadEnter", 96),
    ("NumpadDecimal", 83),
    ("IntlBackslash", 86),
    ("VolumeMute", 113),
    ("VolumeDown", 114),
    ("VolumeUp", 115),
    ("MediaPlayPause", 164),
    ("MediaStop", 166),
    ("MediaTrackNext", 163),
    ("MediaTrackPrevious", 165),
];

static DEVICES: Mutex<Option<[File; 2]>> = Mutex::new(None);

#[derive(Clone, Copy)]
enum Device {
    Keyboard,
    Mouse,
}

#[derive(Clone, Copy)]
pub enum MouseAction {
    Left,
    Right,
    Middle,
    X1,
    X2,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

#[derive(Debug)]
pub enum SubmitError {
    Failed(io::Error),
    Rejected,
}

/// 只向发起授权的进程交付已经配置好的设备，不更改 /dev/uinput 的访问权限。
pub(crate) fn send_devices() -> io::Result<()> {
    let keyboard = Device::Keyboard.open()?;
    let mouse = Device::Mouse.open()?;
    let files = [keyboard.as_fd(), mouse.as_fd()];
    let mut bytes = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = net::SendAncillaryBuffer::new(&mut bytes);
    if !control.push(net::SendAncillaryMessage::ScmRights(&files)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    net::sendmsg(
        io::stdin(),
        &[io::IoSlice::new(b"U")],
        &mut control,
        net::SendFlags::NOSIGNAL,
    )?;
    Ok(())
}

pub(crate) struct Devices;

impl Devices {
    pub(crate) fn receive(socket: &UnixStream) -> io::Result<Self> {
        let mut bytes = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut control = net::RecvAncillaryBuffer::new(&mut bytes);
        let mut tag = [0];
        net::recvmsg(
            socket,
            &mut [io::IoSliceMut::new(&mut tag)],
            &mut control,
            net::RecvFlags::CMSG_CLOEXEC,
        )?;
        let Some(net::RecvAncillaryMessage::ScmRights(mut files)) = control.drain().next() else {
            return Err(io::Error::other("未收到授权的 uinput 设备"));
        };
        let keyboard = File::from(files.next().ok_or(io::ErrorKind::InvalidData)?);
        let mouse = File::from(files.next().ok_or(io::ErrorKind::InvalidData)?);
        let mut slot = DEVICES
            .lock()
            .map_err(|_| io::Error::other("uinput 输出锁已中毒"))?;
        if slot.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        *slot = Some([keyboard, mouse]);
        Ok(Self)
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        *DEVICES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

/// 提交按应用键名标识的物理键边沿。
pub fn keyboard(key: &str, pressed: bool) -> Result<(), SubmitError> {
    let code = KEYS
        .iter()
        .find_map(|&(name, code)| (name == key).then_some(code))
        .ok_or_else(|| {
            SubmitError::Failed(io::Error::new(io::ErrorKind::InvalidInput, "未知键名"))
        })?;
    Device::Keyboard.send(EV_KEY, code, i32::from(pressed))
}

/// 提交鼠标按键边沿，滚轮仅在按下时滚动一格。
pub fn mouse(action: MouseAction, pressed: bool) -> Result<(), SubmitError> {
    let value = i32::from(pressed);
    let (kind, code, delta) = match action {
        MouseAction::Left => (EV_KEY, BTN_LEFT, value),
        MouseAction::Right => (EV_KEY, BTN_RIGHT, value),
        MouseAction::Middle => (EV_KEY, BTN_MIDDLE, value),
        MouseAction::X1 => (EV_KEY, BTN_SIDE, value),
        MouseAction::X2 => (EV_KEY, BTN_EXTRA, value),
        MouseAction::WheelUp => (EV_REL, REL_WHEEL, value),
        MouseAction::WheelDown => (EV_REL, REL_WHEEL, -value),
        MouseAction::WheelLeft => (EV_REL, REL_HWHEEL, -value),
        MouseAction::WheelRight => (EV_REL, REL_HWHEEL, value),
    };
    if kind == EV_REL && delta == 0 {
        return Ok(());
    }
    Device::Mouse.send(kind, code, delta)
}

impl Device {
    #[expect(
        clippy::disallowed_methods,
        reason = "打开的是内核输入设备，而非配置文件"
    )]
    fn open(self) -> io::Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .map_err(|error| {
                io::Error::new(error.kind(), format!("无法打开 /dev/uinput：{error}"))
            })?;
        set_bit(&file, UI_SET_EVBIT, EV_KEY)?;
        let (name, product): (&[u8], u16) = match self {
            Self::Keyboard => {
                for &(_, code) in KEYS {
                    set_bit(&file, UI_SET_KEYBIT, code)?;
                }
                (b"PadNorm Keyboard", 1)
            }
            Self::Mouse => {
                set_bit(&file, UI_SET_EVBIT, EV_REL)?;
                // 声明相对坐标供桌面输入栈识别鼠标设备。
                for axis in [REL_X, REL_Y, REL_HWHEEL, REL_WHEEL] {
                    set_bit(&file, UI_SET_RELBIT, axis)?;
                }
                for button in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA] {
                    set_bit(&file, UI_SET_KEYBIT, button)?;
                }
                (b"PadNorm Mouse", 2)
            }
        };
        let mut setup = libc::uinput_setup {
            id: libc::input_id {
                bustype: BUS_VIRTUAL,
                vendor: 0,
                product,
                version: 1,
            },
            name: [0; libc::UINPUT_MAX_NAME_SIZE],
            ff_effects_max: 0,
        };
        for (target, &byte) in setup.name.iter_mut().zip(name) {
            *target = byte as libc::c_char;
        }
        // 两个请求分别接收 uinput_setup 指针和无参数操作。
        unsafe {
            ioctl_result(libc::ioctl(file.as_raw_fd(), UI_DEV_SETUP, &setup))?;
            ioctl_result(libc::ioctl(file.as_raw_fd(), UI_DEV_CREATE))?;
        }
        Ok(file)
    }

    fn send(self, kind: u16, code: u16, value: i32) -> Result<(), SubmitError> {
        let mut events: [libc::input_event; 2] = unsafe { std::mem::zeroed() };
        events[0].type_ = kind;
        events[0].code = code;
        events[0].value = value;
        events[1].type_ = EV_SYN;
        events[1].code = SYN_REPORT;
        // input_event 使用 Linux C ABI，两个事件在持锁期间按顺序写入。
        let bytes = unsafe {
            std::slice::from_raw_parts(events.as_ptr().cast::<u8>(), std::mem::size_of_val(&events))
        };
        let mut devices = DEVICES
            .lock()
            .map_err(|_| SubmitError::Failed(io::Error::other("uinput 输出锁已中毒")))?;
        let files = devices.as_mut().ok_or(SubmitError::Rejected)?;
        files[self as usize]
            .write_all(bytes)
            .map_err(SubmitError::Failed)
    }
}

fn set_bit(file: &File, request: libc::Ioctl, code: u16) -> io::Result<()> {
    ioctl_result(unsafe { libc::ioctl(file.as_raw_fd(), request, libc::c_int::from(code)) })
}

fn ioctl_result(result: libc::c_int) -> io::Result<()> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
