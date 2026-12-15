//! 工作区共用的 Cargo 构建辅助接口。

use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use fs_kit::copy_if_changed;

const STANDARD_LIBRARY: [&str; 4] = ["-I", "-S", "-X", "utf8"];

/// 当前包的 Cargo 构建输出目录。
pub fn out_dir() -> io::Result<PathBuf> {
    env::var_os("OUT_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))
}

/// 从 Cargo 的 `OUT_DIR` 找到同一配置的产物目录。
pub fn profile_dir(out: &Path) -> io::Result<&Path> {
    out.ancestors()
        .find(|path| path.ends_with("build"))
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("Cargo 输出路径缺少构建配置目录"))
}

/// 查找 Cargo 配置为当前目标选用的构建工具。
#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
pub fn target_tool(tool: &str) -> io::Result<PathBuf> {
    let target = env::var("TARGET").map_err(|_| io::Error::other("Cargo 未提供 TARGET"))?;
    let target_key = target.replace('-', "_");
    let keys = [
        format!("{tool}_{target}"),
        format!("{tool}_{target_key}"),
        tool.into(),
    ];
    for key in &keys {
        println!("cargo:rerun-if-env-changed={key}");
    }
    println!("cargo:rerun-if-env-changed=PATH");
    let (key, program) = keys
        .iter()
        .find_map(|key| env::var_os(key).map(|program| (key, program)))
        .ok_or_else(|| io::Error::other(format!("未配置 {target} 的构建工具 {tool}")))?;
    let program = Path::new(&program);
    let find_executable = |mut path: PathBuf| {
        if cfg!(windows) && !path.is_file() {
            path.as_mut_os_string().push(env::consts::EXE_SUFFIX);
        }
        path.is_file().then_some(path)
    };
    let executable = if program.is_absolute() || program.components().count() > 1 {
        find_executable(program.to_path_buf())
    } else {
        env::var_os("PATH")
            .iter()
            .flat_map(env::split_paths)
            .find_map(|directory| find_executable(directory.join(program)))
    }
    .ok_or_else(|| io::Error::other(format!("找不到 {key} 指定的工具 {}", program.display())))?;
    let executable = std::path::absolute(executable)?;
    println!("cargo:rerun-if-changed={}", executable.display());
    Ok(executable)
}

/// 在 Cargo 的输出目录生成并编译 Windows 资源。
#[expect(
    clippy::disallowed_methods,
    reason = "在 Cargo 的 OUT_DIR 生成资源定义"
)]
pub fn compile_windows_resource(out: &Path, name: &str, resource: &str) -> io::Result<PathBuf> {
    let windres = target_tool("WINDRES")?;
    let source = format!("{name}.rc");
    let object = format!("{name}.o");
    fs::write(out.join(&source), resource)?;
    let status = Command::new(windres)
        .current_dir(out)
        .arg("-I")
        .arg(env::current_dir()?)
        .args(["-i", &source, "-o", &object, "-O", "coff"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "编译 Windows 资源 {name} 失败（{status}）"
        )));
    }
    Ok(out.join(object))
}

/// 追踪源文件与产物，源文件变化或产物缺失时重新部署。
#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
pub fn stage_file(source: &Path, profile: &Path, relative: &str) -> io::Result<()> {
    for path in [source, &profile.join(relative)] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    copy_if_changed(source, profile, Path::new(relative))
}

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
pub fn run_python<T>(
    script: &str,
    invoke: impl Fn(&mut Command) -> io::Result<T>,
) -> io::Result<T> {
    println!("cargo:rerun-if-changed={script}");
    println!("cargo:rerun-if-env-changed=PATH");
    println!(
        "cargo:rerun-if-changed={}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/path_safety.py")
    );
    let (system, venv) = if cfg!(windows) {
        ("python.exe", "../../.venv/Scripts/python.exe")
    } else {
        ("python3", "../../.venv/bin/python3")
    };
    let run = |python| invoke(command(python)?.args(STANDARD_LIBRARY).arg(script));
    run(system).or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound && Path::new(venv).is_file() {
            println!("cargo:rerun-if-changed={venv}");
            run(venv)
        } else {
            Err(error)
        }
    })
}

fn command(python: &str) -> io::Result<Command> {
    if !cfg!(windows) {
        return Ok(Command::new(python));
    }

    // 构建脚本只用标准库。直接从 Cargo 启动基础解释器，避免继承虚拟环境启动器的文件访问限制。
    let detected = Command::new(python)
        .args(STANDARD_LIBRARY)
        .args(["-c", "import sys; print(sys._base_executable)"])
        .stderr(Stdio::inherit())
        .output()?;
    if !detected.status.success() {
        return Err(io::Error::other(format!(
            "无法解析 Python 基础解释器（{}）",
            detected.status
        )));
    }
    let path = std::str::from_utf8(&detected.stdout).map_err(io::Error::other)?;
    let executable = Path::new(path.trim_end_matches(['\r', '\n']));
    if !executable.is_absolute() || !executable.is_file() {
        return Err(io::Error::other("Python 未返回有效的基础解释器路径"));
    }
    Ok(Command::new(executable))
}
