//! 设备隔离与手柄持久设置的衔接。

use std::fmt;
use std::io;

use padnorm_gamepad::discovery::DeviceInfo;
use padnorm_gamepad::discovery::RememberedDevice;
use padnorm_gamepad::isolation::ErrorKind;
use padnorm_gamepad::isolation::Event;
use padnorm_gamepad::isolation::Hooks;
use padnorm_gamepad::isolation::OwnedEntries;
use padnorm_gamepad::isolation::Persistence;
use padnorm_gamepad::isolation::Reconcile;
use padnorm_message::Text;
use padnorm_message::ToText;
use padnorm_message::message;
use padnorm_platform::discovery;
use padnorm_platform::gamepad::find_by_path;
use padnorm_platform::hiding as native;

use crate::integrations::output::Category;
use crate::integrations::output::Output;
use crate::mapping::gamepad::DeviceError;
use crate::settings::ControllerState;
use crate::settings::Settings;

#[derive(Debug)]
pub(crate) struct IsolationError(native::Error);

impl ToText for IsolationError {
    fn to_text(&self) -> Text {
        let (label, with_detail) = match self.0.kind() {
            ErrorKind::Busy => (message::err_isolation_busy(), false),
            ErrorKind::InvalidResponse => (message::err_isolation_invalid_response(), true),
            ErrorKind::IsolationUnconfirmed => (message::err_isolation_unconfirmed(), false),
            ErrorKind::RestoreTimedOut => (message::err_isolation_restore_timeout(), false),
            ErrorKind::RestoreFailed => (message::err_isolation_restore_failed(), true),
            ErrorKind::IncompatibleSettings => {
                (message::err_isolation_incompatible_settings(), true)
            }
            ErrorKind::SettingsChanged => (message::err_isolation_settings_changed(), false),
            ErrorKind::PreparationFailed => (message::err_isolation_preparation_failed(), true),
            ErrorKind::PreparationTimedOut => (message::err_isolation_preparation_timeout(), false),
            ErrorKind::InvalidDevice => (message::err_isolation_invalid_device(), false),
        };
        if with_detail {
            message::message_context(&label, &Text::raw(&self.0))
        } else {
            label
        }
    }
}

impl fmt::Display for IsolationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_text().fmt(formatter)
    }
}

impl std::error::Error for IsolationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

pub(super) fn device_error(error: io::Error) -> io::Error {
    let kind = error.kind();
    let error = match error.downcast::<padnorm_gamepad::OutputError>() {
        Ok(error) => return io::Error::new(kind, DeviceError::Output(error)),
        Err(error) => error,
    };
    let error = match error.downcast::<native::Error>() {
        Ok(error) => return io::Error::new(kind, IsolationError(error)),
        Err(error) => error,
    };
    let error = match error.downcast::<padnorm_platform::gamepad::LoadError>() {
        Ok(error) => return io::Error::new(kind, DeviceError::SdlLoad(error.0, error.1)),
        Err(error) => error,
    };
    match error.downcast::<discovery::Error>() {
        Ok(error) => io::Error::new(kind, DeviceError::Discovery(error)),
        Err(error) => error,
    }
}

pub(super) fn hooks(output: &Output) -> Hooks {
    let output = output.clone();
    Hooks {
        persist: |action, reconcile| {
            let path = Settings::path()?;
            restore_persistence(&path, action, reconcile)
        },
        sync: |only_existing| {
            let path = Settings::path()?;
            if !only_existing || path.is_file() {
                sync_persistent(&path, None)?;
            }
            Ok(())
        },
        report: Box::new(move |event, error| report(&output, event, error)),
        cleanup: |error, cleanup| {
            crate::CleanupError::after_failure(
                device_error(error),
                cleanup.map_err(device_error),
                crate::Cleanup::Device,
            )
        },
    }
}

fn report(output: &Output, event: Event, error: io::Error) {
    let error = crate::integrations::errors::to_text(&device_error(error));
    let text = match event {
        Event::PersistenceSave => {
            output.error(
                Category::Isolation,
                message::err_isolation_persistence(&error),
            );
            return;
        }
        Event::PersistenceRestore => message::err_isolation_persistence(&error),
        Event::RestoreFailed => message::err_device_restore_failed(&error),
        Event::SuspendRestore => message::err_device_suspend_restore(&error),
        Event::CycleFailed => message::err_device_cycle_failed(&error),
        Event::RestoreRetry => message::err_isolation_restore_retry(&error),
        Event::SuspendedRestore => message::err_device_suspended_restore(&error),
        Event::SuspendRetry => message::err_device_restore_retry(&error),
    };
    output.diagnostic(text);
}

pub(crate) fn run_internal_task_if_requested(output: &Output) -> io::Result<bool> {
    native::run_internal_task_if_requested(hooks(output)).map_err(device_error)
}

impl From<&ControllerState> for OwnedEntries {
    fn from(state: &ControllerState) -> Self {
        Self {
            hidden_devices: state.hidden_devices.clone(),
            allowed_clients: state.allowed_clients.clone(),
            owns_activation: state.owns_activation,
        }
    }
}

impl ControllerState {
    fn set_isolation(&mut self, owned: &OwnedEntries) {
        self.hidden_devices.clone_from(&owned.hidden_devices);
        self.allowed_clients.clone_from(&owned.allowed_clients);
        self.owns_activation = owned.owns_activation;
    }
}

/// 在发现设备前恢复持久隐藏；仅增删本程序登记的条目，活动租约结束前不撤销其基线。
pub(crate) fn sync_persistent(
    path: &std::path::Path,
    active_id: Option<&str>,
) -> io::Result<crate::settings::Settings> {
    let mut settings = Settings::current_at(path)?;
    let previous = &settings.controller_state;
    let mut desired = if settings.restore_mapping {
        mapping_entries(previous)
    } else {
        Vec::new()
    };
    if let Some((_, device)) = active_id.and_then(|id| find_by_path(&previous.mapped, id)) {
        desired.extend(device.targets.iter().cloned());
    }
    let mut state = settings.controller_state.clone();
    let owned_entries = native::sync_persistent(&desired, previous.into(), |pending| {
        state = Settings::save_controller_state_at(path, |state| {
            state.set_isolation(pending);
        })?;
        Ok(())
    })
    .map_err(device_error)?;
    state.set_isolation(&owned_entries);
    settings.controller_state = state;
    Ok(settings)
}

pub(super) fn can_restore(settings: &Settings, id: &str) -> bool {
    settings.restore_mapping && find_by_path(&settings.controller_state.mapped, id).is_some()
}

pub(super) fn remember_mapping(
    path: &std::path::Path,
    device: &DeviceInfo,
    restore_id: Option<&str>,
) -> io::Result<Option<ControllerState>> {
    let mapping = RememberedDevice {
        name: device.name.clone(),
        model: device.model.id.to_owned(),
        targets: native::isolation_targets(&device.id).map_err(device_error)?,
    };
    save_mapping(path, &device.id, mapping, restore_id)
}

fn save_mapping(
    path: &std::path::Path,
    id: &str,
    mapping: RememberedDevice,
    restore_id: Option<&str>,
) -> io::Result<Option<ControllerState>> {
    let mut accepted = false;
    let settings = Settings::update_at(path, |settings| {
        // 授权和挂接期间用户可能已取消恢复。核对与写入共用设置写锁及磁盘快照。
        if restore_id.is_some_and(|original| !can_restore(settings, original)) {
            return Ok(());
        }
        settings
            .controller_state
            .set_mapping(restore_id.unwrap_or(id), Some(mapping));
        accepted = true;
        Ok(())
    })?;
    Ok(accepted.then_some(settings.controller_state))
}

/// 持久状态是可独立失败的操作，不能决定租约恢复是否继续。
fn preserve_mapping(
    settings_path: &std::path::Path,
    reconcile: &Reconcile<'_>,
) -> io::Result<Vec<String>> {
    let mut retained = Vec::new();
    crate::settings::Settings::update_at(settings_path, |settings| {
        if settings.restore_mapping {
            let mut owned = (&settings.controller_state).into();
            retained = reconcile(mapping_entries(&settings.controller_state), &mut owned);
            settings.controller_state.set_isolation(&owned);
        }
        Ok(())
    })?;
    Ok(retained)
}

fn mapping_entries(state: &ControllerState) -> Vec<String> {
    state
        .mapped
        .values()
        .flat_map(|device| device.targets.iter().cloned())
        .collect()
}

/// 正常释放只读主进程已保存的意图；只有主进程退出后监护才接管设置写入。
fn restore_persistence(
    path: &std::path::Path,
    action: Persistence<'_>,
    reconcile: &Reconcile<'_>,
) -> io::Result<Vec<String>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    match action {
        Persistence::Save => preserve_mapping(path, reconcile),
        Persistence::Read | Persistence::ReadDevice(_) => {
            let settings = crate::settings::Settings::read_existing_at(path)?;
            Ok(if settings.restore_mapping {
                let state = &settings.controller_state;
                let targets = if let Persistence::ReadDevice(id) = action {
                    find_by_path(&state.mapped, id)
                        .map(|(_, device)| device.targets.clone())
                        .unwrap_or_default()
                } else {
                    mapping_entries(state)
                };
                reconcile(targets, &mut state.into())
            } else {
                Vec::new()
            })
        }
        Persistence::Recover => {
            crate::settings::Settings::load_at(path)?;
            preserve_mapping(path, reconcile)
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/device/hiding_test.rs"]
mod tests;
