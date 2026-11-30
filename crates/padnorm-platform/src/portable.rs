//! 无原生桌面后端时可用的标准库实现。

pub mod filesystem {
    use std::fs::Metadata;
    use std::io;
    use std::path::Path;
    use std::path::PathBuf;

    #[expect(clippy::disallowed_methods, reason = "标准库回退实现统一路径链接检查")]
    pub fn is_link(metadata: &Metadata) -> bool {
        metadata.file_type().is_symlink()
    }

    pub fn case_insensitive() -> bool {
        false
    }

    pub fn relative_resource(path: &Path) -> io::Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    pub fn file_stamp(_: &Metadata) -> Option<(u64, u64, u64)> {
        None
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
