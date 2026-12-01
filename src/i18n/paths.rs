use std::fmt;
use std::io;

use ::files::PathError;

#[derive(Debug)]
struct LocalizedPathError(PathError);

impl fmt::Display for LocalizedPathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match &self.0 {
            PathError::Relative(path) => i18n!(err_path_relative, path = path.display()),
            PathError::Parent(path) => i18n!(err_path_parent, path = path.display()),
            PathError::Outside(path) => i18n!(err_path_outside, path = path.display()),
            PathError::Link(path) => i18n!(err_path_link, path = path.display()),
        };
        formatter.write_str(&message)
    }
}

impl std::error::Error for LocalizedPathError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

pub(crate) fn localize(error: io::Error) -> io::Error {
    let kind = error.kind();
    match error.downcast::<PathError>() {
        Ok(error) => io::Error::new(kind, LocalizedPathError(error)),
        Err(error) => error,
    }
}
