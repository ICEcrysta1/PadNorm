//! 无原生桌面后端时可用的标准库实现。

pub mod filesystem {
    use std::borrow::Cow;
    use std::fs::Metadata;
    use std::io;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    #[expect(clippy::disallowed_methods, reason = "标准库回退实现统一路径链接检查")]
    pub fn is_link(metadata: &Metadata) -> bool {
        metadata.file_type().is_symlink()
    }

    pub fn case_insensitive() -> bool {
        false
    }

    /// 保留 LuaJIT 文件接口所需的原生路径字节。
    pub fn lua_path_bytes(path: &Path) -> io::Result<Cow<'_, [u8]>> {
        #[cfg(unix)]
        {
            Ok(Cow::Borrowed(path.as_os_str().as_bytes()))
        }
        #[cfg(not(unix))]
        {
            let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
            Ok(Cow::Borrowed(path.as_bytes()))
        }
    }

    #[cfg(all(unix, feature = "test-support"))]
    pub mod test_support {
        use std::fs;
        use std::io;
        use std::path::Path;

        pub fn create_directory_link(target: &Path, link: &Path) -> io::Result<()> {
            std::os::unix::fs::symlink(target, link)
        }

        pub fn remove_directory_link(link: &Path) -> io::Result<()> {
            fs::remove_file(link)
        }
    }
}

pub mod locale {
    pub fn ui_language() -> &'static str {
        ""
    }
}

pub mod directory_watch {
    use std::io;
    use std::path::Path;
    use std::time::Duration;

    pub enum ChangeWatch {}

    impl ChangeWatch {
        pub fn new(_: &Path) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }

        pub fn arm(&mut self) -> bool {
            match *self {}
        }

        pub fn wait(&mut self, _: Duration) -> io::Result<Option<()>> {
            match *self {}
        }

        pub fn cancel(&mut self) {
            match *self {}
        }
    }
}
