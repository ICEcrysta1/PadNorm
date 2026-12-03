use std::borrow::Cow;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::io;

macro_rules! define_text {
    (
        {$($plain:ident),+ $(,)?}
        {$($key:ident($($field:ident: $kind:ident),+) => ($($args:tt)+);)+}
    ) => {
        /// 消息标识与原始参数，可由不同显示端重新渲染。
        #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[allow(non_camel_case_types)]
        pub enum Text {
            Raw(String),
            Localized {
                entries: BTreeMap<String, String>,
                default_language: String,
            },
            Segments(Vec<Self>),
            KeyboardKey(String),
            Shift(usize),
            $($plain,)+
            $($key { $($field: Box<Self>),+ },)+
        }

        impl fmt::Display for Text {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self {
                    Self::Raw(value) | Self::KeyboardKey(value) => formatter.write_str(value),
                    Self::Localized { entries, default_language } => {
                        formatter.write_str(entries.get(default_language).map_or("", String::as_str))
                    }
                    Self::Segments(parts) => {
                        for part in parts {
                            fmt::Display::fmt(part, formatter)?;
                        }
                        Ok(())
                    }
                    Self::Shift(layer) => write!(formatter, "Shift{layer}"),
                    $(Self::$plain => formatter.write_str(stringify!($plain)),)+
                    $(Self::$key { $($field),+ } => {
                        formatter.write_str(stringify!($key))?;
                        $(write!(formatter, " {}={}", stringify!($field), $field)?;)+
                        Ok(())
                    })+
                }
            }
        }

        pub mod message {
            use super::Text;
            use super::ToText;

            $(pub const fn $plain() -> Text { Text::$plain })+
            $(
                pub fn $key($($field: &message_arg!($kind)),+) -> Text {
                    Text::$key { $($field: Box::new(message_value!($kind, $field))),+ }
                }
            )+
        }
    };
}

macro_rules! message_arg {
    (Display) => { (impl ToText + ?Sized) };
    (Debug) => { (impl std::fmt::Debug + ?Sized) };
}

macro_rules! message_value {
    (Display, $value:ident) => {
        $value.to_text()
    };
    (Debug, $value:ident) => {
        Text::Raw(format!("{:?}", $value))
    };
}

crate::catalog!(define_text);

impl Error for Text {}

#[derive(Debug)]
struct WithSource {
    text: Text,
    source: Box<dyn Error + Send + Sync>,
}

impl fmt::Display for WithSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text.fmt(formatter)
    }
}

impl Error for WithSource {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

impl Text {
    /// 第三方、系统和用户提供的原始细节。
    pub fn raw(value: impl ToString) -> Self {
        Self::Raw(value.to_string())
    }

    pub fn localized(entries: BTreeMap<String, String>, default_language: &str) -> Self {
        Self::Localized {
            entries,
            default_language: default_language.to_owned(),
        }
    }

    pub fn segments(parts: Vec<Self>) -> Self {
        Self::Segments(parts)
    }

    pub fn keyboard_key(code: &str) -> Self {
        Self::KeyboardKey(code.to_owned())
    }

    pub fn shift(layer: usize) -> Self {
        Self::Shift(layer)
    }

    pub fn with_source(
        self,
        source: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> impl Error + Send + Sync {
        WithSource {
            text: self,
            source: source.into(),
        }
    }

    pub fn from_io(error: &io::Error) -> Self {
        if let Some(inner) = error.get_ref() {
            if let Some(text) = inner.downcast_ref::<Self>() {
                return text.clone();
            }
            if let Some(wrapped) = inner.downcast_ref::<WithSource>() {
                return wrapped.text.clone();
            }
            if let Some(wrapped) = inner.downcast_ref::<io::Error>() {
                return Self::from_io(wrapped);
            }
        }
        Self::raw(error)
    }
}

impl From<String> for Text {
    fn from(value: String) -> Self {
        Self::Raw(value)
    }
}

impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self::raw(value)
    }
}

impl From<io::Error> for Text {
    fn from(error: io::Error) -> Self {
        Self::from_io(&error)
    }
}

/// 将原始字段或结构化错误作为消息参数。
pub trait ToText {
    fn to_text(&self) -> Text;
}

impl<T: ToText + ?Sized> ToText for &T {
    fn to_text(&self) -> Text {
        (*self).to_text()
    }
}

impl ToText for Text {
    fn to_text(&self) -> Text {
        self.clone()
    }
}

impl ToText for io::Error {
    fn to_text(&self) -> Text {
        Text::from_io(self)
    }
}

macro_rules! raw_arguments {
    ($($ty:ty),+ $(,)?) => {$(
        impl ToText for $ty {
            fn to_text(&self) -> Text {
                Text::raw(self)
            }
        }
    )+};
}

raw_arguments!(
    str,
    String,
    Cow<'_, str>,
    std::path::Display<'_>,
    std::net::SocketAddr,
    bool,
    usize,
    u64,
    u32,
    u16,
    u8,
    isize,
    i64,
    i32,
    i16,
    i8,
    f64,
    f32,
);

impl ToText for std::path::Path {
    fn to_text(&self) -> Text {
        Text::raw(self.display())
    }
}

impl ToText for std::path::PathBuf {
    fn to_text(&self) -> Text {
        self.as_path().to_text()
    }
}
