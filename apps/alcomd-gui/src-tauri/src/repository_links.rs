use std::sync::Mutex;

use alcomd_protocol::IntegrationSettings;
use tauri::{AppHandle, Manager};

use crate::desktop_associations::ASSOCIATIONS;

#[cfg(any(target_os = "linux", test))]
#[path = "repository_links/linux.rs"]
pub(crate) mod linux;

#[derive(Default)]
pub(crate) struct AssociationRegistration {
    desired: Mutex<Option<IntegrationSettings>>,
    applied: Mutex<Option<IntegrationSettings>>,
}

pub(crate) fn registration_available(app: &AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    {
        app.env().appimage.is_some()
            || gio::DesktopAppInfo::new(concat!(env!("ALCOMD_LINUX_DESKTOP_ID"), ".desktop"))
                .is_some()
    }
    #[cfg(windows)]
    {
        let _ = app;
        let Ok(exe) = tauri::utils::platform::current_exe().and_then(std::fs::canonicalize) else {
            return false;
        };
        matches!(
            alcomd_platform::windows_managed_installation(&exe),
            Ok(None | Some((alcomd_platform::WindowsInstallChannel::Msi, _)))
        )
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = app;
        false
    }
}

fn automatic_registration_allowed(available: bool, development: bool, suppressed: bool) -> bool {
    available && !development && !suppressed
}

pub(crate) fn registration_suppressed() -> bool {
    std::env::var_os("ALCOMD_DISABLE_VCC_REGISTRATION").is_some()
}

pub(crate) fn accept_registration_preference(app: &AppHandle, settings: IntegrationSettings) {
    let registration = app.state::<AssociationRegistration>();
    let Ok(mut desired) = registration.desired.lock() else {
        return;
    };
    if desired.replace(settings) == Some(settings) {
        return;
    }
    if automatic_registration_allowed(
        registration_available(app),
        cfg!(debug_assertions) || tauri::is_dev(),
        registration_suppressed(),
    ) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if apply_registration(&app, false).is_err() {
                eprintln!("ALCOMD could not apply its desktop association preferences");
            }
        });
    }
}

pub(crate) fn apply_registration(app: &AppHandle, force: bool) -> Result<(), &'static str> {
    if registration_suppressed() || !registration_available(app) {
        return Err("desktop_associations_unavailable");
    }
    let registration = app.state::<AssociationRegistration>();
    let mut applied = registration
        .applied
        .lock()
        .map_err(|_| "desktop_associations_registration_failed")?;
    let settings = registration
        .desired
        .lock()
        .map_err(|_| "desktop_associations_unavailable")?
        .ok_or("desktop_associations_unavailable")?;
    if !force && *applied == Some(settings) {
        return Ok(());
    }
    let mut failed = false;
    for association in ASSOCIATIONS {
        let enabled = (association.enabled)(&settings);
        if !force && applied.is_some_and(|previous| (association.enabled)(&previous) == enabled) {
            continue;
        }
        let action = if enabled {
            Registration::Register
        } else {
            Registration::Remove
        };
        if set_registration(app, association.name, association.protocol, action).is_err() {
            failed = true;
        }
    }
    if failed {
        return Err("desktop_associations_registration_failed");
    }
    *applied = Some(settings);
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Registration {
    Remove,
    Register,
    #[cfg(not(target_os = "macos"))]
    MakeDefault,
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn register_default_candidate(
    app: &AppHandle,
    spec: &crate::desktop_associations::AssociationSpec,
) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let registration = app.state::<AssociationRegistration>();
    let _guard = registration.applied.lock().map_err(|_| ErrorKind::Other)?;
    if !registration_available(app)
        || !registration
            .desired
            .lock()
            .map_err(|_| ErrorKind::Other)?
            .is_some_and(|settings| (spec.enabled)(&settings))
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    set_registration(app, spec.name, spec.protocol, Registration::MakeDefault)
}

fn set_registration(
    app: &AppHandle,
    name: &str,
    protocol: bool,
    action: Registration,
) -> std::io::Result<()> {
    let enabled = action != Registration::Remove;
    #[cfg(windows)]
    {
        let exe = tauri::utils::platform::current_exe()?;
        alcomd_platform::set_user_desktop_association(
            name,
            protocol,
            &app.config().identifier,
            &app.package_info().name,
            &alcomd_platform::external_filesystem_path(&exe),
            enabled,
        )
    }
    #[cfg(target_os = "linux")]
    {
        use gio::prelude::AppInfoExt;
        let request_default = action == Registration::MakeDefault;
        let mime = if protocol {
            format!("x-scheme-handler/{name}")
        } else {
            format!("application/x-{name}")
        };
        if let Some(image) = app.env().appimage {
            let applications = app
                .path()
                .data_dir()
                .map_err(std::io::Error::other)?
                .join("applications");
            let config = app.config();
            let title = config
                .product_name
                .as_deref()
                .unwrap_or(&app.package_info().name);
            linux::set_registration(
                &applications,
                &config.identifier,
                title,
                std::path::Path::new(&image),
                name,
                &mime,
                action,
            )?;
            if request_default {
                let id = format!("{}.{name}.desktop", config.identifier);
                gio::DesktopAppInfo::from_filename(applications.join(id))
                    .ok_or(std::io::ErrorKind::NotFound)?
                    .set_as_default_for_type(&mime)
                    .map_err(std::io::Error::other)?;
            }
            Ok(())
        } else {
            let desktop =
                gio::DesktopAppInfo::new(concat!(env!("ALCOMD_LINUX_DESKTOP_ID"), ".desktop"))
                    .ok_or(std::io::ErrorKind::NotFound)?;
            if enabled {
                desktop
                    .add_supports_type(&mime)
                    .map_err(std::io::Error::other)?;
                if request_default {
                    desktop
                        .set_as_default_for_type(&mime)
                        .map_err(std::io::Error::other)?;
                }
                Ok(())
            } else {
                desktop
                    .remove_supports_type(&mime)
                    .map_err(std::io::Error::other)
            }
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (app, name, protocol, enabled, action);
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_release_sessions_register_automatically() {
        assert!(automatic_registration_allowed(true, false, false));
        assert!(!automatic_registration_allowed(false, false, false));
        assert!(!automatic_registration_allowed(true, true, false));
        assert!(!automatic_registration_allowed(true, false, true));
    }
}
