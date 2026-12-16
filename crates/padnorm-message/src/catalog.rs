//! 共用的消息标识和具名参数声明。

#[doc(hidden)]
#[macro_export]
macro_rules! catalog {
    ($apply:ident) => {
        $apply! {
          {
                ui_reload,
                ui_save_apply,
                ui_defaults,
                ui_working,
                ui_saving,
                ui_unreadable,
                ui_local,
                ui_online,
                ui_official,
                ui_third_party,
                ui_unspecified,
                ui_source,
                ui_author,
                ui_just_now,
                ui_add,
                ui_reading,
                ui_unread,
                ui_workspace,
                mapping_title,
                other_configuration_title,
                other_configuration_output_model,
                other_configuration_output_mode,
                other_configuration_output_mode_hint,
                other_configuration_default_output,
                other_configuration_touchpad_split,
                other_configuration_touchpad_split_hint,
                other_configuration_adaptive_triggers,
                plugin_title,
                settings_title,
                plugin_breadcrumb,
                settings_breadcrumb,
                settings_global_configuration,
                device_thread_stopped,
                device_gamepad,
                device_standard_gamepad,
                device_disconnected,
                device_sdl_wired,
                device_sdl_wireless,
                device_starting,
                device_stopping,
                device_takeover_unavailable,
                device_debug_preview,
                device_connect_hint,
                profile_rename,
                profile_copy,
                profile_add,
                profile_import,
                profile_import_title,
                profile_export,
                profile_export_title,
                profile_yaml_filter,
                profile_reset,
                profile_delete,
                err_mapping_registered,
                err_mapping_rename_default,
                profile_external_change,
                profile_list_title,
                profile_name,
                profile_actions_hint,
                profile_default,
                mapping_loading,
                mapping_layer,
                mapping_no_plugin,
                ui_stick,
                mapping_reset_stick,
                ui_trigger,
                mapping_reset_trigger,
                ui_button,
                mapping_reset_button,
                mapping_reset_region,
                ui_keyboard,
                ui_mouse,
                ui_system,
                ui_plugin,
                mapping_properties,
                mapping_press_mapping,
                mapping_region_dirty,
                mapping_property_dirty,
                mapping_apply_hint,
                mapping_settings_saved,
                mapping_edit_apply_hint,
                mapping_touch,
                mapping_press,
                mapping_unmapped,
                mapping_mapped,
                mapping_behavior,
                mapping_turbo,
                mapping_turbo_hint,
                mapping_toggle_mode,
                mapping_shift_toggle_hint,
                mapping_toggle_hint,
                mapping_pass_through_shift,
                mapping_pass_through_shift_hint,
                mapping_type,
                mapping_type_gamepad,
                mapping_type_keyboard,
                mapping_type_plugin,
                mapping_mapped_to,
                mapping_additional_plugins,
                mapping_curve_custom,
                mapping_curve_strength,
                mapping_curve_point_count,
                mapping_custom_digital_preview,
                mapping_curve_output,
                mapping_output_mode,
                mapping_response_curve,
                mapping_stick_advanced,
                mapping_invert_y,
                mapping_invert_y_hint,
                mapping_circular,
                mapping_circular_hint,
                mapping_trigger_preview_hint,
                mapping_trigger_advanced,
                mapping_default_actuation,
                mapping_quick_trigger,
                mapping_quick_trigger_hint,
                mapping_curve_linear,
                mapping_curve_ease_in,
                mapping_curve_ease_out,
                mapping_analog_trigger,
                mapping_digital_trigger,
                mapping_turbo_period,
                mapping_turbo_jitter,
                mapping_inner_deadzone,
                mapping_outer_deadzone,
                mapping_sensitivity,
                mapping_start_deadzone,
                mapping_end_range,
                mapping_actuation,
                gamepad_button_a,
                gamepad_button_b,
                gamepad_button_x,
                gamepad_button_y,
                gamepad_button_cross,
                gamepad_button_circle,
                gamepad_button_square,
                gamepad_button_triangle,
                gamepad_dpad_up,
                gamepad_dpad_right,
                gamepad_dpad_down,
                gamepad_dpad_left,
                gamepad_left_shoulder,
                gamepad_right_shoulder,
                gamepad_left_trigger,
                gamepad_right_trigger,
                gamepad_left_stick,
                gamepad_right_stick,
                gamepad_left_stick_press,
                gamepad_right_stick_press,
                gamepad_back,
                gamepad_start,
                gamepad_button_xbox,
                gamepad_button_share,
                gamepad_create,
                gamepad_options,
                gamepad_button_ps,
                gamepad_button_minus,
                gamepad_button_plus,
                gamepad_button_home,
                gamepad_mute,
                gamepad_capture,
                gamepad_button_c,
                gamepad_touchpad,
                gamepad_touchpad_left,
                gamepad_touchpad_right,
                gamepad_left_touchpad,
                gamepad_left_touchpad_left,
                gamepad_left_touchpad_right,
                gamepad_right_touchpad,
                gamepad_right_touchpad_left,
                gamepad_right_touchpad_right,
                gamepad_quick_access,
                gamepad_left_stick_touch,
                gamepad_right_stick_touch,
                gamepad_left_grip_touch,
                gamepad_right_grip_touch,
                gamepad_touchpad_press,
                gamepad_left_paddle1,
                gamepad_right_paddle1,
                gamepad_left_paddle2,
                gamepad_right_paddle2,
                gamepad_button_gl,
                gamepad_button_gr,
                gamepad_left_fn,
                gamepad_right_fn,
                plugin_filter_all,
                plugin_filter_enabled,
                plugin_filter_disabled,
                plugin_filter_updates,
                plugin_sort_name,
                plugin_sort_time,
                plugin_sort_recent,
                plugin_search,
                plugin_no_matches,
                plugin_install_file,
                plugin_local_library,
                plugin_local_empty,
                plugin_enabled_empty,
                plugin_disabled_empty,
                plugin_load_failed,
                plugin_runtime_failed,
                plugin_configuration,
                plugin_config_connect_hint,
                plugin_config_no_button,
                plugin_config_unsupported_button,
                plugin_details,
                plugin_select_hint,
                plugin_integration,
                plugin_license,
                plugin_license_reserved,
                plugin_capabilities,
                plugin_buttons,
                plugin_no_extra_controls,
                plugin_unreadable_capabilities,
                plugin_integration_status,
                plugin_available_in_mapping,
                plugin_available_in_themes,
                plugin_identity_hint,
                plugin_disabled,
                plugin_running,
                plugin_starting,
                plugin_waiting_gamepad,
                plugin_config_save,
                plugin_uninstall,
                plugin_uninstall_hint,
                plugin_check_updates,
                plugin_online_library,
                plugin_checking,
                plugin_unchecked,
                plugin_online_empty,
                plugin_install,
                plugin_fetch_failed,
                plugin_official_repository,
                plugin_third_party_repository,
                settings_restore_mapping,
                settings_restore_mapping_hint,
                settings_persistent_mapping,
                settings_remembered_controller,
                settings_no_remembered_devices,
                settings_other,
                settings_interface_language,
                settings_interface_language_hint,
                settings_interface_theme,
                settings_default_theme,
                settings_interface_theme_hint,
                settings_interface_font,
                settings_follow_theme,
                settings_interface_font_hint,
                settings_status_reloading,
                settings_status_dirty,
                settings_status_loading_sources,
                settings_status_synced,
                settings_online_repositories,
                settings_add_repository,
                settings_repository_address_hint,
                settings_repository_warning,
                settings_pending_apply,
                key_control_left,
                key_control_right,
                key_shift_left,
                key_shift_right,
                key_alt_left,
                key_alt_right,
                key_meta_left,
                key_meta_right,
                key_space,
                key_context_menu,
                key_numpad0,
                key_numpad1,
                key_numpad2,
                key_numpad3,
                key_numpad4,
                key_numpad5,
                key_numpad6,
                key_numpad7,
                key_numpad8,
                key_numpad9,
                key_numpad_divide,
                key_numpad_multiply,
                key_numpad_subtract,
                key_numpad_add,
                key_numpad_enter,
                key_numpad_decimal,
                key_volume_mute,
                key_volume_down,
                key_volume_up,
                key_media_play_pause,
                key_media_stop,
                key_media_track_next,
                key_media_track_previous,
                mouse_left,
                mouse_right,
                mouse_middle,
                mouse_x1,
                mouse_x2,
                mouse_wheel_up,
                mouse_wheel_down,
                mouse_wheel_left,
                mouse_wheel_right,
                app_error_title,
                err_device_thread_panicked,
                err_desktop_backend_unavailable,
                err_program_directory,
                err_settings_positive_height,
                err_settings_empty_devices,
                err_settings_exe_directory,
                err_settings_missing_filename,
                err_settings_external_change,
                err_mapping_sensitivity,
                err_mapping_actuation,
                err_mapping_deadzone,
                err_mapping_profile_name,
                err_mapping_delete_registered,
                err_mapping_delete_default,
                err_mapping_switch_registered,
                err_mapping_external_change,
                err_mapping_target_syntax,
                err_mapping_empty_target,
                err_mapping_single_target,
                err_mapping_turbo_interval,
                err_mapping_turbo_jitter,
                err_mapping_shift_turbo,
                err_plugin_preview_png,
                err_plugin_config_path,
                err_plugin_empty_name,
                err_plugin_reaper_panicked,
                err_plugin_invalid_manifest,
                err_plugin_toggle_interrupted,
                err_plugin_missing_manifest,
                err_plugin_no_config,
                err_plugin_config_changed,
                err_plugin_manifest_filter,
                err_plugin_manifest_title,
                err_plugin_offline_guid,
                err_plugin_update_directory,
                err_plugin_backup_exists,
                err_plugin_stop_interrupted,
                err_plugin_select_manifest,
                err_plugin_file_directory,
                err_plugin_missing_main,
                err_plugin_already_installed,
                err_plugin_contains_library,
                err_plugin_install_registration,
                err_plugin_not_listed,
                err_plugin_uninstall_directory,
                err_plugin_connection_timeout,
                err_plugin_output_overload,
                err_plugin_input_overload,
                err_plugin_worker_exited,
                err_plugin_execution_timeout,
                err_plugin_initialization_timeout,
                err_plugin_worker_directory,
                err_plugin_worker_endpoint,
                err_plugin_missing_start,
                err_plugin_unexpected_theme,
                err_plugin_duplicate_start,
                err_plugin_curve_argument,
                err_plugin_curve_unavailable,
                err_repository_exists,
                err_repository_remove,
                err_repository_toggle,
                err_repository_manifest_mismatch,
                err_repository_missing_main,
                err_repository_http,
                err_repository_github_name,
                err_repository_github_root,
                err_device_release_keyboard,
                err_device_release_mouse,
                err_device_restore,
                err_plugin_restore,
                err_plugin_cleanup_directory,
                err_cleanup_write,
                err_device_release_first,
                err_device_no_profile,
                err_device_thread_stopped,
                err_isolation_busy,
                err_isolation_invalid_response,
                err_isolation_unconfirmed,
                err_isolation_restore_timeout,
                err_isolation_restore_failed,
                err_isolation_incompatible_settings,
                err_isolation_settings_changed,
                err_isolation_preparation_failed,
                err_isolation_preparation_timeout,
                err_isolation_invalid_device,
                err_device_property,
                err_device_unsupported,
                err_device_usb_port,
                err_device_bus_create,
                err_device_usbip_cancel_timeout,
                err_device_identity,
                err_device_xbox_capacity,
                err_device_output_ready_timeout,
                err_device_feedback_lock,
                err_input_press,
                err_input_release,
                err_input_output,
                err_ui_svg_buffer,
                err_ui_svg_empty,
                err_ui_outline_path,
                err_ui_hit_region,
                err_ui_outline_transform,
                err_ui_outline_vector,
                err_ui_native_window,
                err_ui_layout_duplicate,
                err_ui_layout_unsupported,
                err_ui_layout_outline,
                err_ui_layout_anchor,
                err_ui_layout_incomplete,
                message_title,
                message_mapping,
                message_settings,
                message_isolation,
                message_plugin,
                message_device,
                message_app,
                device_failed,
          }
          {
                ui_minutes_ago(minutes: Display) => (minutes);
                ui_hours_ago(hours: Display) => (hours);
                ui_days_ago(days: Display) => (days);
                mapping_breadcrumb(device: Display, profile: Display) => (device, profile);
                err_device_sdl_load(path: Display, error: Display) => (path, error = error);
                profile_import_dialog_error(error: Display) => (error = error);
                profile_export_dialog_error(error: Display) => (error = error);
                profile_copy_name(name: Display) => (name = name);
                err_mapping_rename_rollback(error: Display, rollback: Display) => (error = error, rollback = rollback);
                mapping_curve_point(number: Display, axis: Display) => (number, axis);
                err_mapping_curve_strength(minimum: Display, maximum: Display) => (minimum, maximum);
                err_mapping_curve_points(minimum: Display, maximum: Display) => (minimum, maximum);
                mapping_native_actuation_hint(threshold: Display, maximum: Display) => (threshold, maximum);
                err_plugin_slider_pair(field: Display) => (field);
                plugin_enabled_count(count: Display) => (count = count);
                plugin_update_version(version: Display) => (version);
                plugin_last_check(age: Display) => (age = age);
                plugin_online_counts(enabled_count: Display, updates: Display) => (enabled_count = enabled_count, updates = updates);
                plugin_previous_count(count: Display) => (count);
                plugin_count(count: Display) => (count);
                plugin_index_updated(age: Display) => (age);
                app_error(error: Display) => (error = error);
                err_settings_finite_width(name: Display) => (name = name);
                err_settings_duplicate_device(device: Display) => (device = device);
                err_settings_device(device: Display, error: Display) => (device = device, error = error);
                err_settings_yaml_profile(device: Display, name: Display) => (device = device, name = name);
                err_settings_duplicate_profile(device: Display, name: Display) => (device = device, name = name);
                err_settings_active_profile(profile: Display, device: Display) => (profile, device = device);
                err_settings_missing_device(device: Display) => (device = device);
                err_settings_invalid_name(name: Display) => (name = name);
                err_mapping_delete_rollback(error: Display, rollback: Display) => (error = error, rollback = rollback);
                err_path_relative(path: Display) => (path = path);
                err_path_parent(path: Display) => (path = path);
                err_path_outside(path: Display) => (path = path);
                err_path_link(path: Display) => (path = path);
                err_mapping_axis_kind(axis: Display) => (axis = axis);
                err_plugin_operation_lock(error: Display) => (error = error);
                err_device_neutral_frame(error: Display) => (error = error);
                err_mapping_unknown_target(field: Display, expected: Display) => (field = field, expected = expected);
                err_mapping_duplicate_axis_plugin(index: Display, axis: Display) => (index = index, axis = axis);
                err_mapping_self_shift(index: Display, system: Display) => (index = index, system = system);
                err_mapping_missing_button(button: Debug) => (button = button);
                err_plugin_unloaded(plugin: Display, control: Display) => (plugin, control);
                err_plugin_directory(path: Display, error: Display) => (path, error = error);
                err_plugin_guid_occupied(guid: Display) => (guid);
                err_plugin_guid_sources(guid: Display) => (guid);
                err_plugin_relative_file(file: Display) => (file = file);
                err_plugin_duplicate_guid(guid: Display) => (guid);
                err_plugin_duplicate_control(plugin: Display, control: Display) => (plugin, control);
                err_plugin_icon(plugin: Display, path: Display, error: Display) => (plugin, path, error = error);
                err_plugin_duplicate_field(field: Display) => (field);
                err_plugin_slider(field: Display) => (field);
                err_plugin_physical_control(field: Display) => (field);
                err_plugin_invalid_guid(guid: Debug) => (guid = guid);
                err_plugin_invalid_id(id: Debug) => (id = id);
                err_plugin_save_usage(error: Display) => (error = error);
                err_plugin_open_file(error: Display) => (error = error);
                err_plugin_regular_file(file: Display) => (file = file);
                err_theme_unavailable(id: Display) => (id);
                err_theme_duplicate(plugin: Display, theme: Display) => (plugin, theme);
                err_plugin_execution_failed(error: Display) => (error = error);
                err_repository_duplicate(url: Display) => (url);
                err_repository_duplicate_guid(guid: Display) => (guid);
                err_repository_invalid_url(error: Display) => (error = error);
                err_cleanup(previous: Display, context: Display, error: Display) => (previous = previous, context = context, error = error);
                err_device_restore_failed(error: Display) => (error = error);
                err_device_suspend_restore(error: Display) => (error = error);
                err_device_cycle_failed(error: Display) => (error = error);
                err_isolation_restore_retry(error: Display) => (error = error);
                err_device_suspended_restore(error: Display) => (error = error);
                err_device_restore_retry(error: Display) => (error = error);
                err_device_usbip_start(address: Display) => (address);
                err_device_usbip_cleanup(error: Display) => (error = error);
                err_device_library(path: Display, error: Display) => (path, error = error);
                err_device_output_attach(model: Display) => (model);
                err_device_output_feedback(model: Display) => (model);
                err_device_output_submit(model: Display) => (model);
                err_device_disconnected(model: Display) => (model);
                err_input_send_failed(context: Display, error: Display) => (context = context, error = error);
                err_input_rejected(context: Display) => (context = context);
                err_input_keyboard(key: Display, action: Display) => (key = key, action = action);
                err_input_mouse(action: Display, verb: Display) => (action = action, verb = verb);
                err_input_keyboard_release(error: Display) => (error = error);
                err_input_mouse_release(error: Display) => (error = error);
                err_ui_save_layout(error: Display) => (error = error);
                err_theme_color(field: Display) => (field);
                err_ui_svg_outline(id: Display) => (id = id);
                err_ui_native_frame(error: Display) => (error = error);
                err_isolation_persistence(error: Display) => (error = error);
                message_context(context: Display, message: Display) => (context = context, message = message);
          }
        }
    };
}
