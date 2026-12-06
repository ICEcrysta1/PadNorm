//! 嵌入应用图标和版本资源并部署第三方许可声明。

use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use resvg::tiny_skia;
use resvg::usvg;

const LOGO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../branding/padnorm-logo.svg"
);

fn main() -> io::Result<()> {
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => embed_windows_resources()?,
        Ok("linux") if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") => {
            let out = PathBuf::from(
                env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
            );
            padnorm_build::stage_sdl(padnorm_build::profile_dir(&out)?, "linux")?;
        }
        _ => {}
    }
    padnorm_build::stage_third_party_notices()
}

#[expect(clippy::disallowed_macros, reason = "Cargo 构建指令通过 stdout 发送")]
fn embed_windows_resources() -> io::Result<()> {
    let out = PathBuf::from(
        env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo 未提供 OUT_DIR"))?,
    );
    println!("cargo:rerun-if-changed={LOGO}");
    write_application_icon(&out)?;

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
        r#"PADNORM_ICON ICON "padnorm.ico"
1 VERSIONINFO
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
    let object = padnorm_build::compile_windows_resource(&out, "windows-app", &resource)?;
    println!("cargo:rustc-link-arg-bin=padnorm={}", object.display());
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "构建时读取品牌素材并向 Cargo 的 OUT_DIR 写入生成的图标"
)]
fn write_application_icon(out: &Path) -> io::Result<()> {
    // 向右下方投影，让黑色标志看起来浮在白色底板之上。
    const ICON_ART: &str = r##"</title>
  <defs>
    <filter id="raised" filterUnits="userSpaceOnUse" x="0" y="0" width="128" height="128"
            color-interpolation-filters="sRGB">
      <feDropShadow dx="2" dy="4" stdDeviation="2.5" flood-color="#000000" flood-opacity=".36"/>
    </filter>
  </defs>
  <rect width="128" height="128" rx="22" fill="#FFFFFF"/>
  <g transform="translate(12.8 10.8) scale(.8)" filter="url(#raised)">"##;
    const SIZES: [u16; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

    let source = fs::read_to_string(LOGO)?
        .replace("#FFFFFF", "#000000")
        .replacen("</title>", ICON_ART, 1)
        .replacen("</svg>", "</g></svg>", 1);
    let svg = usvg::Tree::from_str(&source, &usvg::Options::default()).map_err(io::Error::other)?;
    let mut images = Vec::new();
    for size in SIZES {
        let mut image = tiny_skia::Pixmap::new(size.into(), size.into())
            .ok_or_else(|| io::Error::other("无法分配应用图标像素缓冲"))?;
        let transform = tiny_skia::Transform::from_scale(
            f32::from(size) / svg.size().width(),
            f32::from(size) / svg.size().height(),
        );
        resvg::render(&svg, transform, &mut image.as_mut());
        images.push((size, image.encode_png().map_err(io::Error::other)?));
    }

    // ICO 由六字节头、每帧十六字节的目录项和对应的 PNG 数据组成。
    let mut ico = vec![0, 0, 1, 0];
    ico.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (size, png) in &images {
        // ICO 目录中的零表示 256 像素。
        let side = size.to_le_bytes()[0];
        let length = u32::try_from(png.len()).map_err(io::Error::other)?;
        ico.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&length.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += length;
    }
    for (_, png) in images {
        ico.extend_from_slice(&png);
    }
    fs::write(out.join("padnorm.ico"), ico)
}
