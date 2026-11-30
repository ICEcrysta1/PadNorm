//! 设备隔离与手柄持久设置的衔接。

use std::io;

use padnorm_platform::discovery;
use padnorm_platform::hiding as native;
use padnorm_platform::hiding::Event;
use padnorm_platform::hiding::LeaseInfo;
use padnorm_platform::hiding::OwnedEntries;
use padnorm_platform::hiding::Persistence;

use crate::i18n::message;
use crate::mapping::gamepad::DeviceError;
use crate::settings::Settings;

#[derive(Debug)]
pub(crate) struct HidHideError(pub native::HidHideError);

impl std::error::Error for HidHideError {}

pub(super) fn localize_error(error: io::Error) -> io::Error {
    let kind = error.kind();
    let error = match error.downcast::<native::HidHideError>() {
        Ok(error) => return io::Error::new(kind, HidHideError(error)),
        Err(error) => error,
    };
    match error.downcast::<discovery::Error>() {
        Ok(error) => io::Error::new(
            kind,
            match error {
                discovery::Error::HidPath => DeviceError::HidPath,
                discovery::Error::Property => DeviceError::Property,
                discovery::Error::InstanceKind => DeviceError::InstanceKind,
                discovery::Error::UsbPort => DeviceError::UsbPort,
            },
        ),
        Err(error) => error,
    }
}

const HOOKS: native::Hooks = native::Hooks {
    persist: |lease, action| {
        let path = crate::files::directory()?.join("settings.yaml");
        restore_persistence(lease, &path, action)
    },
    sync: |only_existing| {
        let path = crate::files::directory()?.join("settings.yaml");
        if !only_existing || path.is_file() {
            sync_persistent(&path, None)?;
        }
        Ok(())
    },
    report,
    cleanup: |error, cleanup| {
        crate::CleanupError::after_failure(
            localize_error(error),
            cleanup.map_err(localize_error),
            crate::Cleanup::Device,
        )
    },
};

fn report(event: Event, error: io::Error) {
    let error = localize_error(error);
    let text = match event {
        Event::PersistenceSave => {
            crate::messages::error(
                crate::messages::Category::Hidhide,
                message::err_hidhide_persistence(&error),
            );
            return;
        }
        Event::PersistenceRestore => message::err_hidhide_persistence(&error),
        Event::RestoreFailed => message::err_device_restore_failed(&error),
        Event::SuspendRestore => message::err_device_suspend_restore(&error),
        Event::CycleFailed => message::err_device_cycle_failed(&error),
        Event::RestoreRetry => message::err_hidhide_restore_retry(&error),
        Event::SuspendedRestore => message::err_device_suspended_restore(&error),
        Event::SuspendRetry => message::err_device_restore_retry(&error),
    };
    padnorm_platform::notification::diagnostic(text);
}

pub(super) struct HidingLease(native::HidingLease);

impl HidingLease {
    pub(super) fn refresh(&mut self) -> io::Result<()> {
        self.0.refresh().map_err(localize_error)
    }

    pub(super) fn release(&mut self) -> io::Result<()> {
        self.0.release().map_err(localize_error)
    }
}

pub(super) fn activate<T>(
    instance_id: &str,
    prepare_device: impl FnOnce(&str) -> io::Result<T>,
) -> io::Result<(HidingLease, T)> {
    native::activate(instance_id, HOOKS, prepare_device)
        .map(|(lease, device)| (HidingLease(lease), device))
        .map_err(localize_error)
}

pub fn run_guardian_if_requested() -> io::Result<bool> {
    native::run_guardian_if_requested(HOOKS).map_err(localize_error)
}

pub(super) fn reconnect_device(instance: &str) -> io::Result<()> {
    native::reconnect_device(instance).map_err(localize_error)
}

pub(super) fn suspend_device(instance: &str) -> io::Result<native::SuspendedDevice> {
    native::suspend_device(instance, report).map_err(localize_error)
}

fn contains(entries: &[String], value: &str) -> bool {
    entries
        .iter()
        .any(|entry| discovery::same_path(entry, value))
}

/// 在发现设备前恢复持久隐藏；仅增删本程序登记的条目，活动租约结束前不撤销其基线。
pub(crate) fn sync_persistent(
    path: &std::path::Path,
    active_id: Option<&str>,
) -> io::Result<crate::settings::Settings> {
    let mut settings = Settings::current_at(path)?;
    let previous = &settings.controller_state;
    let mut desired = Vec::new();
    if settings.restore_mapping {
        for instances in previous.mapped.values() {
            for instance in instances {
                if !contains(&desired, instance) {
                    desired.push(instance.clone());
                }
            }
        }
    }
    if let Some(instances) = active_id.and_then(|id| previous.mapped.get(id)) {
        for instance in instances {
            if !contains(&desired, instance) {
                desired.push(instance.clone());
            }
        }
    }
    let mut state = settings.controller_state.clone();
    let owned_entries = native::sync_persistent(
        &desired,
        OwnedEntries {
            hidden: previous.hidden.clone(),
            applications: previous.applications.clone(),
            activated: previous.activated,
        },
        |pending| {
            state = Settings::save_controller_state_at(path, |state| {
                state.hidden.clone_from(&pending.hidden);
                state.applications.clone_from(&pending.applications);
                state.activated = pending.activated;
            })?;
            Ok(())
        },
    )
    .map_err(localize_error)?;
    state.hidden = owned_entries.hidden;
    state.applications = owned_entries.applications;
    state.activated = owned_entries.activated;
    settings.controller_state = state;
    Ok(settings)
}

pub(crate) fn remember_mapping(
    path: &std::path::Path,
    id: &str,
    name: Option<&str>,
) -> io::Result<crate::settings::ControllerState> {
    let instances = name
        .map(|_| native::mapping_instances(id).map_err(localize_error))
        .transpose()?;
    crate::settings::Settings::save_controller_state_at(path, |state| {
        if let Some(name) = name {
            state.mapped.insert(
                id.to_owned(),
                instances.expect("登记持久映射前已读取设备实例"),
            );
            state.device_names.insert(id.to_owned(), name.to_owned());
        } else {
            state.mapped.remove(id);
            state.device_names.remove(id);
        }
    })
}

/// 持久状态是可独立失败的操作，不能决定租约恢复是否继续。
fn preserve_mapping(
    plan: LeaseInfo<'_>,
    settings_path: &std::path::Path,
) -> io::Result<Vec<String>> {
    let mut retained = Vec::new();
    crate::settings::Settings::update_at(settings_path, |settings| {
        if settings.restore_mapping {
            retained = settings
                .controller_state
                .mapped
                .values()
                .flatten()
                .cloned()
                .collect();
            // 活动期间开启持久隐藏时，原租约新增的条目转交给持久状态，避免退出时先暴露实体。
            for instance in plan.instance_ids {
                if contains(&retained, instance)
                    && !contains(plan.baseline_hidden, instance)
                    && !contains(&settings.controller_state.hidden, instance)
                {
                    settings.controller_state.hidden.push(instance.clone());
                }
            }
            if !retained.is_empty() {
                if !plan.baseline_has_executable
                    && !contains(&settings.controller_state.applications, plan.executable)
                {
                    settings
                        .controller_state
                        .applications
                        .push(plan.executable.to_owned());
                }
                settings.controller_state.activated |= !plan.baseline_active;
            }
        }
        Ok(())
    })?;
    Ok(retained)
}

/// 正常释放只读主进程已保存的意图；只有主进程退出后监护才接管设置写入。
fn restore_persistence(
    plan: LeaseInfo<'_>,
    path: &std::path::Path,
    action: Persistence,
) -> io::Result<Vec<String>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    match action {
        Persistence::Save => preserve_mapping(plan, path),
        Persistence::Read => {
            let settings = crate::settings::Settings::read_existing_at(path)?;
            Ok(if settings.restore_mapping {
                // 只保留已完成所有权移交的条目；主进程保存失败时仍须归还本租约新增的隐藏。
                settings
                    .controller_state
                    .mapped
                    .into_values()
                    .flatten()
                    .filter(|instance| {
                        contains(&settings.controller_state.hidden, instance)
                            || contains(plan.baseline_hidden, instance)
                    })
                    .collect()
            } else {
                Vec::new()
            })
        }
        Persistence::Recover => {
            crate::settings::Settings::load_at(path)?;
            preserve_mapping(plan, path)
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/src/mapping/gamepad/device/hiding_test.rs"]
mod tests;
