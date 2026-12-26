use serde::Serialize;
use tauri::AppHandle;

use crate::repository_links::{
    apply_registration, registration_available, registration_suppressed,
};

pub(crate) struct AssociationSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: bool,
    pub enabled: fn(&alcomd_protocol::IntegrationSettings) -> bool,
}

pub(crate) const ASSOCIATIONS: [AssociationSpec; 8] = [
    AssociationSpec {
        id: "alcomd",
        name: env!("ALCOMD_URI_SCHEME"),
        protocol: true,
        enabled: |settings| settings.handle_alcomd_links,
    },
    AssociationSpec {
        id: "vcc",
        name: "vcc",
        protocol: true,
        enabled: |settings| settings.handle_vcc_links,
    },
    AssociationSpec {
        id: "alcom",
        name: "alcom",
        protocol: true,
        enabled: |settings| settings.handle_alcom_links,
    },
    AssociationSpec {
        id: "repositoryList",
        name: env!("ALCOMD_REPOSITORY_LIST_EXTENSION"),
        protocol: false,
        enabled: |settings| settings.handle_repository_lists,
    },
    AssociationSpec {
        id: "template",
        name: env!("ALCOMD_TEMPLATE_EXTENSION"),
        protocol: false,
        enabled: |settings| settings.handle_templates,
    },
    AssociationSpec {
        id: "extension",
        name: env!("ALCOMD_EXTENSION_EXTENSION"),
        protocol: false,
        enabled: |settings| settings.handle_extension_packages,
    },
    AssociationSpec {
        id: "alcomRepositoryList",
        name: "alcomrepositories",
        protocol: false,
        enabled: |settings| settings.handle_alcom_repository_lists,
    },
    AssociationSpec {
        id: "alcomTemplate",
        name: "alcomtemplate",
        protocol: false,
        enabled: |settings| settings.handle_alcom_templates,
    },
];

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Handler {
    Alcomd,
    Other,
    None,
    Unknown,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Association {
    id: &'static str,
    value: String,
    handler: Handler,
    registered: Option<bool>,
    manageable: bool,
    default_only: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DesktopAssociations {
    protocols: Vec<Association>,
    files: Vec<Association>,
    can_open_default_apps: bool,
    request_default_on_enable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssociationRefresh {
    snapshot: DesktopAssociations,
    registration_failed: bool,
}

fn snapshot(app: &AppHandle) -> DesktopAssociations {
    let manageable = registration_available(app) && !registration_suppressed();
    let mut protocols = Vec::new();
    let mut files = Vec::new();
    for spec in ASSOCIATIONS {
        let handler = platform::handler(spec.name, spec.protocol);
        let local = platform::registered(app, spec.name, spec.protocol);
        let association = Association {
            id: spec.id,
            value: if spec.protocol {
                format!("{}://", spec.name)
            } else {
                format!(".{}", spec.name)
            },
            handler,
            registered: if !manageable && matches!(handler, Handler::Alcomd) {
                Some(true)
            } else {
                local
            },
            manageable,
            default_only: cfg!(target_os = "macos") && !registration_suppressed(),
        };
        if spec.protocol {
            protocols.push(association);
        } else {
            files.push(association);
        }
    }
    DesktopAssociations {
        protocols,
        files,
        can_open_default_apps: cfg!(windows),
        request_default_on_enable: cfg!(target_os = "linux"),
    }
}

#[tauri::command]
pub(crate) async fn gui_desktop_associations(
    app: AppHandle,
) -> Result<DesktopAssociations, &'static str> {
    tauri::async_runtime::spawn_blocking(move || snapshot(&app))
        .await
        .map_err(|_| "desktop_associations_unavailable")
}

#[tauri::command]
pub(crate) async fn gui_refresh_desktop_associations(
    app: AppHandle,
    force: bool,
    default_ids: Vec<String>,
) -> Result<AssociationRefresh, &'static str> {
    tauri::async_runtime::spawn_blocking(move || {
        let registration_failed = if default_ids.is_empty() {
            registration_available(&app)
                && !registration_suppressed()
                && apply_registration(&app, force).is_err()
        } else {
            request_defaults(&app, &default_ids).is_err()
        };
        AssociationRefresh {
            snapshot: snapshot(&app),
            registration_failed,
        }
    })
    .await
    .map_err(|_| "desktop_associations_unavailable")
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn requested_associations(ids: &[String]) -> std::io::Result<Vec<AssociationSpec>> {
    if ids.is_empty() || ids.len() > ASSOCIATIONS.len() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let selected: Vec<_> = ASSOCIATIONS
        .into_iter()
        .filter(|spec| ids.iter().any(|id| id == spec.id))
        .collect();
    if selected.len() != ids.len() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(selected)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn request_defaults(_: &AppHandle, _: &[String]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn request_defaults(app: &AppHandle, ids: &[String]) -> std::io::Result<()> {
    if registration_suppressed() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let selected = requested_associations(ids)?;
    for spec in selected {
        #[cfg(target_os = "macos")]
        platform::request_default(spec.name, spec.protocol)?;
        #[cfg(target_os = "linux")]
        crate::repository_links::register_default_candidate(app, &spec)?;
    }
    #[cfg(target_os = "macos")]
    let _ = app;
    Ok(())
}

#[tauri::command]
pub(crate) async fn gui_open_default_apps_settings(app: AppHandle) -> Result<(), &'static str> {
    if !cfg!(windows) {
        return Err("default_apps_settings_unavailable");
    }
    tauri::async_runtime::spawn_blocking(move || {
        open_default_apps(&app).map_err(|_| "default_apps_settings_unavailable")
    })
    .await
    .map_err(|_| "default_apps_settings_unavailable")?
}

fn open_default_apps(app: &AppHandle) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let selector = if alcomd_platform::windows_in_store_package()? {
            let family = alcomd_platform::windows_store_package_family()
                .ok_or(std::io::ErrorKind::NotFound)?;
            format!("registeredAUMID={family}%21Desktop")
        } else {
            format!("registeredAppUser={}", app.config().identifier)
        };
        open::that(format!("ms-settings:defaultapps?{selector}"))
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
mod platform {
    use tauri::AppHandle;

    use super::Handler;

    pub(super) fn handler(name: &str, protocol: bool) -> Handler {
        let key = if protocol {
            name.to_owned()
        } else {
            format!(".{name}")
        };
        match alcomd_platform::default_association_executable(&key, protocol) {
            Ok(Some(path)) => {
                let Ok(own) = tauri::utils::platform::current_exe() else {
                    return Handler::Unknown;
                };
                let display_path = alcomd_platform::external_filesystem_path(&own);
                // Shell registrations can name external locations. Compare the configured
                // handler path without opening it or contacting a share.
                if [own.as_path(), display_path.as_ref()]
                    .iter()
                    .any(|candidate| path.as_os_str().eq_ignore_ascii_case(candidate.as_os_str()))
                {
                    Handler::Alcomd
                } else {
                    Handler::Other
                }
            }
            Ok(None) => Handler::None,
            Err(_) => Handler::Unknown,
        }
    }

    pub(super) fn registered(app: &AppHandle, name: &str, protocol: bool) -> Option<bool> {
        if alcomd_platform::windows_in_store_package().ok()? {
            return Some(true);
        }
        if !super::registration_available(app) {
            return None;
        }
        let exe = tauri::utils::platform::current_exe().ok()?;
        alcomd_platform::user_desktop_association_registered(
            name,
            protocol,
            &app.config().identifier,
            &alcomd_platform::external_filesystem_path(&exe),
        )
        .ok()
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use gio::prelude::AppInfoExt;
    use tauri::{AppHandle, Manager};

    use super::Handler;

    const DESKTOP_ID: &str = concat!(env!("ALCOMD_LINUX_DESKTOP_ID"), ".desktop");

    pub(super) fn handler(name: &str, protocol: bool) -> Handler {
        let app = if protocol {
            gio::AppInfo::default_for_uri_scheme(name)
        } else {
            // Query by filename only. An unknown type has no extension-specific handler.
            let (content_type, uncertain) =
                gio::content_type_guess(Some(format!("file.{name}")), &[]);
            if gio::content_type_is_unknown(&content_type) {
                return Handler::None;
            }
            if uncertain {
                return Handler::Unknown;
            }
            gio::AppInfo::default_for_type(&content_type, false)
        };
        match app {
            Some(app) => match app.id().as_deref() {
                Some(id)
                    if id == DESKTOP_ID
                        || id == format!("{}.{name}.desktop", env!("ALCOMD_LINUX_DESKTOP_ID")) =>
                {
                    Handler::Alcomd
                }
                Some(_) => Handler::Other,
                None => Handler::Unknown,
            },
            None => Handler::None,
        }
    }

    pub(super) fn registered(app: &AppHandle, name: &str, protocol: bool) -> Option<bool> {
        if let Some(image) = app.env().appimage {
            let id = format!("{}.{name}.desktop", env!("ALCOMD_LINUX_DESKTOP_ID"));
            return Some(
                gio::DesktopAppInfo::new(&id).is_some_and(|entry| entry.executable() == image),
            );
        }
        let mime = if protocol {
            format!("x-scheme-handler/{name}")
        } else {
            format!("application/x-{name}")
        };
        Some(
            gio::AppInfo::all_for_type(&mime)
                .iter()
                .any(|app| app.id().as_deref() == Some(DESKTOP_ID)),
        )
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::sel;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSObjectProtocol, NSString, NSURL};
    use objc2_uniform_type_identifiers::UTType;
    use tauri::AppHandle;

    use super::Handler;

    pub(super) fn handler(name: &str, protocol: bool) -> Handler {
        objc2::rc::autoreleasepool(|_| {
            let workspace = NSWorkspace::sharedWorkspace();
            let url = if protocol {
                let Some(address) = scheme_url(name) else {
                    return Handler::Unknown;
                };
                workspace.URLForApplicationToOpenURL(&address)
            } else {
                let Some(content_type) =
                    UTType::typeWithFilenameExtension(&NSString::from_str(name))
                else {
                    return Handler::None;
                };
                if content_type.isDynamic() {
                    return Handler::None;
                }
                file_type_handler(&workspace, &content_type)
            };
            let Some(url) = url else { return Handler::None };
            if url == NSBundle::mainBundle().bundleURL() {
                Handler::Alcomd
            } else {
                Handler::Other
            }
        })
    }

    pub(super) fn request_default(name: &str, protocol: bool) -> std::io::Result<()> {
        objc2::rc::autoreleasepool(|_| {
            let bundle = NSBundle::mainBundle();
            let id = bundle
                .bundleIdentifier()
                .ok_or(std::io::ErrorKind::NotFound)?;
            let name = NSString::from_str(name);
            let target = if protocol {
                name
            } else {
                UTType::typeWithFilenameExtension(&name)
                    .filter(|ty| !ty.isDynamic())
                    .ok_or(std::io::ErrorKind::NotFound)?
                    .identifier()
            };
            alcomd_platform::desktop::macos_request_default(
                &bundle.bundleURL(),
                &id,
                &target,
                protocol,
            )
        })
    }

    fn file_type_handler(
        workspace: &NSWorkspace,
        content_type: &UTType,
    ) -> Option<Retained<NSURL>> {
        if workspace.respondsToSelector(sel!(URLForApplicationToOpenContentType:)) {
            return workspace.URLForApplicationToOpenContentType(content_type);
        }
        alcomd_platform::desktop::macos_application_for_content_type(&content_type.identifier())
    }

    fn scheme_url(name: &str) -> Option<Retained<NSURL>> {
        NSURL::URLWithString(&NSString::from_str(&format!("{name}://vpm/addRepo")))
    }

    pub(super) fn registered(_: &AppHandle, name: &str, protocol: bool) -> Option<bool> {
        objc2::rc::autoreleasepool(|_| {
            if !protocol {
                return None;
            }
            let workspace = NSWorkspace::sharedWorkspace();
            if !workspace.respondsToSelector(sel!(URLsForApplicationsToOpenURL:)) {
                return None;
            }
            let url = scheme_url(name)?;
            let own = NSBundle::mainBundle().bundleURL();
            Some(
                workspace
                    .URLsForApplicationsToOpenURL(&url)
                    .iter()
                    .any(|app| app == own),
            )
        })
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod platform {
    use super::{AppHandle, Handler};

    pub(super) fn handler(_: &str, _: bool) -> Handler {
        Handler::Unknown
    }

    pub(super) fn registered(_: &AppHandle, _: &str, _: bool) -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_requests_select_only_known_protocols_and_files_once() {
        for spec in ASSOCIATIONS {
            let selected =
                requested_associations(&[spec.id.to_owned()]).expect("known desktop association");
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].name, spec.name);
            assert_eq!(selected[0].protocol, spec.protocol);
        }
        assert!(requested_associations(&["vcc".into(), "template".into()]).is_ok());
        assert!(requested_associations(&["vcc".into(), "vcc".into()]).is_err());
        assert!(requested_associations(&["template".into(), "unknown".into()]).is_err());
        assert!(requested_associations(&[]).is_err());
    }
}
