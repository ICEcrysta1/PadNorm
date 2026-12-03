//! 将第三方许可声明放入应用构建产物目录。

fn main() -> std::io::Result<()> {
    padnorm_build::stage_third_party_notices()
}
