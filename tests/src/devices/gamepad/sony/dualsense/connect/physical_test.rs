use super::*;
use std::io::Write;
use windows_sys::Win32::{
    Storage::FileSystem::PIPE_ACCESS_INBOUND,
    System::{
        Pipes::{ConnectNamedPipe, CreateNamedPipeW},
        Threading::SetEvent,
    },
};

#[test]
fn wake_preserves_pending_read_and_drop_finishes_cancellation() {
    let path = format!(r"\\.\pipe\padnorm-hid-test-{}", std::process::id());
    let name: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let handle = own_handle(unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
            0,
            1,
            4096,
            4096,
            0,
            null(),
        )
    })
    .unwrap();
    let mut client = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    let _ = unsafe { ConnectNamedPipe(handle.as_raw_handle(), null_mut()) };
    let handle = Arc::new(handle);
    let event = own_handle(unsafe { CreateEventW(null(), 1, 0, null()) }).unwrap();
    let wake = own_handle(unsafe { CreateEventW(null(), 1, 1, null()) }).unwrap();
    let mut physical = Physical {
        transport: Transport::Usb,
        control: Mutex::new(PhysicalControl {
            io: HidControl {
                handle: Arc::clone(&handle),
            },
            bluetooth: None,
        }),
        handle,
        input_event: event,
        input: Box::new(PendingInput {
            bytes: [0; 78],
            overlapped: unsafe { std::mem::zeroed() },
            pending: false,
        }),
        descriptor: vec![],
        instance_id: "test".into(),
    };
    assert!(
        physical
            .read_with_wake(wake.as_raw_handle())
            .unwrap()
            .is_none()
    );
    assert!(physical.input.pending);
    let pending = &physical.input.overlapped as *const _;
    for _ in 0..3 {
        assert!(
            physical
                .read_with_wake(wake.as_raw_handle())
                .unwrap()
                .is_none()
        );
        assert_eq!(pending, &physical.input.overlapped as *const _);
        assert!(physical.input.pending);
    }
    unsafe {
        ResetEvent(wake.as_raw_handle());
    }
    let mut bytes = [0; 64];
    bytes[0] = 1;
    client.write_all(&bytes).unwrap();
    assert_eq!(
        unsafe { WaitForSingleObject(physical.input_event.as_raw_handle(), 250) },
        WAIT_OBJECT_0
    );
    // 输入和插件事件同时就绪时，优先完成真实报告。
    unsafe {
        SetEvent(wake.as_raw_handle());
    }
    assert_eq!(
        physical
            .read_with_wake(wake.as_raw_handle())
            .unwrap()
            .unwrap()
            .as_bytes(),
        &bytes
    );
    assert!(!physical.input.pending);
    unsafe {
        SetEvent(wake.as_raw_handle());
    }
    assert!(
        physical
            .read_with_wake(wake.as_raw_handle())
            .unwrap()
            .is_none()
    );
    let started = Instant::now();
    drop(physical);
    assert!(started.elapsed() < Duration::from_millis(100));
}
