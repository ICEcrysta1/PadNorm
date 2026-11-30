use std::fmt;

use crate::paths::PathError;

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Relative(path) => i18n!(err_path_relative, path = path.display()),
            Self::Parent(path) => i18n!(err_path_parent, path = path.display()),
            Self::Outside(path) => i18n!(err_path_outside, path = path.display()),
            Self::Link(path) => i18n!(err_path_link, path = path.display()),
        };
        formatter.write_str(&message)
    }
}
