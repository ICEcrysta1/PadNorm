use super::*;

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "保留旧句柄以模拟设备拔出后节点名被复用"
)]
fn reused_input_path_does_not_belong_to_the_original_lease() -> io::Result<()> {
    let path = env::temp_dir().join(format!("padnorm-input-{}", std::process::id()));
    let held = File::create_new(&path)?;
    let identity = Identity::from(&held.metadata()?);
    identity.verify(&path)?;
    fs::remove_file(&path)?;
    let absent = identity.verify(&path);
    let _replacement = File::create_new(&path)?;
    let replaced = identity.verify(&path);
    fs::remove_file(&path)?;
    for result in [absent, replaced] {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
    }
    Ok(())
}
