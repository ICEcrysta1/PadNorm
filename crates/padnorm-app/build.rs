//! 嵌入应用版本资源并部署第三方许可声明。

use std::env;
use std::io;
use std::path::PathBuf;

fn main() -> io::Result<()> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_version_info()?;
    }
    padnorm_build::stage_third_party_notices()
}

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn embed_windows_version_info() -> io::Result<()> {
    let compiler = padnorm_build::llvm_mingw_compiler()?;
    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    let version = env!("CARGO_PKG_VERSION");
    let numbers = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ",",
        env!("CARGO_PKG_VERSION_MINOR"),
        ",",
        env!("CARGO_PKG_VERSION_PATCH"),
        ",0"
    );
    let resource = format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "PadNorm"
            VALUE "FileVersion", "{version}"
            VALUE "ProductName", "PadNorm"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );
    let object =
        padnorm_build::compile_windows_resource(&compiler, &out, "windows-version", &resource)?;
    println!("cargo:rustc-link-arg-bin=padnorm={}", object.display());
    Ok(())
}
