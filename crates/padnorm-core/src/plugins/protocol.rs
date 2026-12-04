//! 插件输入快照与宿主和子进程间的消息格式。

use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PluginInput {
    pub(crate) frame: padnorm_plugin_api::InputFrameData<
        Arc<padnorm_plugin_api::InputState>,
        Arc<padnorm_plugin_api::BindingConfig>,
    >,
    /// 当前有效曲线；Lua 的 host.curves 只保留稳定函数，这里更新其求值数据。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) curves: BTreeMap<String, Arc<crate::mapping::gamepad::AxisConfig>>,
    /// 当前有效绑定来源；独立于局部配置字段，供宿主判断是否需要 Reset。
    #[serde(skip)]
    pub(crate) sources: BTreeMap<String, String>,
}

#[cfg(test)]
impl From<padnorm_plugin_api::InputFrame> for PluginInput {
    fn from(frame: padnorm_plugin_api::InputFrame) -> Self {
        Self {
            frame: padnorm_plugin_api::InputFrameData {
                raw: Arc::new(frame.raw),
                controls: frame.controls,
                touchpad: frame.touchpad,
                binding_config: frame
                    .binding_config
                    .into_iter()
                    .map(|(id, config)| (id, Arc::new(config)))
                    .collect(),
            },
            ..Self::default()
        }
    }
}

#[cfg(padnorm_desktop)]
pub(super) mod ipc {
    use std::io;
    use std::sync::Arc;

    use padnorm_plugin_api::Manifest;

    use super::PluginInput;

    #[derive(serde::Serialize, serde::Deserialize)]
    pub(in crate::plugins) enum Request {
        Theme(
            Arc<Manifest>,
            padnorm_plugin_api::Configuration,
            crate::settings::Language,
            String,
        ),
        Start(
            Arc<Manifest>,
            padnorm_plugin_api::Configuration,
            crate::settings::Language,
        ),
        Init(padnorm_plugin_api::Configuration),
        Language(crate::settings::Language),
        Input {
            context: u64,
            reset: Option<padnorm_plugin_api::ResetReason>,
            input: Arc<PluginInput>,
        },
        Stop,
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    pub(in crate::plugins) enum Response {
        Warning(String),
        Event(WorkerEvent),
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    pub(in crate::plugins) enum WorkerEvent {
        Theme(Box<padnorm_plugin_api::ThemeAppearance>),
        Ready,
        UpdateRequested,
        Output {
            context: u64,
            output: padnorm_plugin_api::OutputFrame,
        },
        Error(padnorm_message::Text),
    }

    pub(in crate::plugins) async fn send_message(
        writer: &mut (impl tokio::io::AsyncWrite + Unpin),
        message: &impl serde::Serialize,
    ) -> io::Result<()> {
        use tokio::io::AsyncWriteExt;
        let bytes = serde_json::to_vec(message).map_err(io::Error::other)?;
        writer
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .await?;
        writer.write_all(&bytes).await?;
        writer.flush().await
    }

    pub(in crate::plugins) async fn receive_message<T: serde::de::DeserializeOwned>(
        reader: &mut (impl tokio::io::AsyncRead + Unpin),
    ) -> io::Result<T> {
        use tokio::io::AsyncReadExt;
        let mut length = [0; 4];
        reader.read_exact(&mut length).await?;
        let mut bytes = vec![0; u32::from_le_bytes(length) as usize];
        reader.read_exact(&mut bytes).await?;
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }
}
