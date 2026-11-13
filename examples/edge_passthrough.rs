//! USB或蓝牙Edge转发入口；参数依次为扩展DLL、运行秒数（0为持续）、可选转换后报告记录路径。

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use padnorm::devices::gamepad::sony::dualsense_edge::{Passthrough, run_guardian_if_requested};
    use std::{
        fs::File,
        io::{self, BufWriter, Write},
        path::PathBuf,
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    if run_guardian_if_requested()? {
        return Ok(());
    }
    static STOP: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn interrupt(_: u32) -> i32 {
        STOP.store(true, Ordering::Relaxed);
        1
    }
    let mut args = std::env::args_os().skip(1);
    let library = match args.next() {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()?.with_file_name("libVIIPER_raw.dll"),
    };
    // 在隔离或重连实体设备之前检查运行库，默认路径与示例 EXE 同级。
    let library = library.canonicalize().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("无法读取虚拟手柄运行库 {}：{error}", library.display()),
        )
    })?;
    let seconds: u64 = args
        .next()
        .map(|s| s.to_string_lossy().parse())
        .transpose()
        .map_err(io::Error::other)?
        .unwrap_or(0);
    let mut capture = args
        .next()
        .map(File::create)
        .transpose()?
        .map(BufWriter::new);
    if args.next().is_some() {
        return Err(io::Error::other(
            "参数：DLL路径 [运行秒数] [原始报告记录路径]",
        ));
    }
    let mut passthrough = Passthrough::open(library, 0)?;
    if unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    println!("READY：实体 Edge 已隔离，按 Ctrl+C 结束并恢复。");
    io::stdout().flush()?;
    let started = Instant::now();
    let mut count = 0_u64;
    while !STOP.load(Ordering::Relaxed)
        && (seconds == 0 || started.elapsed() < Duration::from_secs(seconds))
    {
        if let Some(report) = passthrough.forward()? {
            count += 1;
            if let Some(output) = &mut capture {
                output.write_all(report.as_bytes())?;
            }
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    if let Some(output) = &mut capture {
        output.flush()?;
    }
    drop(passthrough);
    println!(
        "报告数={count}，运行={elapsed:.3}s，源转发频率={:.3}Hz",
        count as f64 / elapsed
    );
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("当前 Edge 转发入口仅支持 Windows USB或蓝牙。");
}
