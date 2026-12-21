use crate::portable_cli::{Action, Status};

#[tauri::command]
pub(crate) async fn gui_portable_menu(
    window: tauri::WebviewWindow,
    action: Action,
) -> Result<Status, &'static str> {
    const UNAVAILABLE: &str = "portable_menu_unavailable";
    if window.label() != "main" {
        return Err(UNAVAILABLE);
    }
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        let app = window.app_handle().clone();
        tauri::async_runtime::spawn_blocking(move || menu::run(&app, action))
            .await
            .map_err(|_| UNAVAILABLE)?
            .map_err(|_| UNAVAILABLE)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = action;
        Ok(Status::Unsupported)
    }
}

#[cfg(any(target_os = "linux", test))]
mod menu {
    use super::*;
    use crate::repository_links::linux::desktop_header;
    use std::{
        fs,
        io::{self, Write},
        path::Path,
    };

    const ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

    #[cfg(target_os = "linux")]
    pub(super) fn run(app: &tauri::AppHandle, action: Action) -> io::Result<Status> {
        use alcomd_platform::{
            DataConfig, linux_appimage_integration_directory, linux_mounted_appimage_runtime,
            lock_linux_portable_cli, registered_linux_appimage,
        };
        use tauri::Manager;
        let Some(image) = app.env().appimage else {
            return Ok(Status::Unsupported);
        };
        let exe = std::env::current_exe()?;
        if linux_mounted_appimage_runtime(&exe)?.is_none() {
            return Ok(Status::Unsupported);
        }
        let data = DataConfig::default();
        let private = linux_appimage_integration_directory(&data)?;
        let image = fs::canonicalize(image)?;
        // Read-only menu and CLI probes run concurrently on page load.
        let _lock = if matches!(action, Action::Status) {
            None
        } else {
            Some(lock_linux_portable_cli(&private)?)
        };
        if registered_linux_appimage(&data)?.as_ref() != Some(&image) {
            return Err(io::Error::other("inactive AppImage"));
        }
        let applications = app
            .path()
            .data_dir()
            .map_err(io::Error::other)?
            .join("applications");
        let entry = applications.join(concat!(
            env!("ALCOMD_LINUX_DESKTOP_ID"),
            ".AppImage.desktop"
        ));
        let name = app
            .config()
            .product_name
            .as_deref()
            .unwrap_or(&app.package_info().name);
        apply(
            action,
            &entry,
            &private,
            name,
            image.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        )
    }

    fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() && m.len() <= 65536 => fs::read(path).map(Some),
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn publish(path: &Path, content: &[u8], replace: bool) -> io::Result<()> {
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(content)?;
        tmp.as_file().sync_all()?;
        if replace {
            tmp.persist(path)?;
        } else {
            tmp.persist_noclobber(path)?;
        }
        Ok(())
    }

    fn apply(
        action: Action,
        entry: &Path,
        private: &Path,
        name: &str,
        image: &str,
    ) -> io::Result<Status> {
        let icon = private.join("menu.png");
        let receipt = private.join("menu-entry");
        let icon_path = icon
            .to_str()
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or(io::ErrorKind::InvalidInput)?
            .replace('\\', r"\\");
        let contents = format!(
            "{}\nIcon={icon_path}\nTerminal=false\nCategories=Development;\n",
            desktop_header(name, image)?
        )
        .into_bytes();
        let existing = match read(entry) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(Status::Conflict),
            other => other?,
        };
        let saved = read(&receipt)?;
        if existing.is_some() && existing != saved {
            return Ok(Status::Conflict);
        }
        let ready_icon = read(&icon)?;
        match action {
            Action::Status => Ok(match existing {
                None if saved.is_none() => Status::Disabled,
                Some(ref value) if *value == contents && ready_icon.as_deref() == Some(ICON) => {
                    Status::Enabled
                }
                _ => Status::NeedsRepair,
            }),
            Action::Remove => {
                if existing.is_some() {
                    fs::remove_file(entry)?;
                }
                if saved.is_some() {
                    fs::remove_file(receipt)?;
                }
                if ready_icon.as_deref() == Some(ICON) {
                    fs::remove_file(icon)?;
                }
                Ok(Status::Disabled)
            }
            Action::Enable => {
                if ready_icon.as_deref() != Some(ICON) {
                    publish(&icon, ICON, ready_icon.is_some())?;
                }
                publish(&receipt, &contents, saved.is_some())?;
                if let Err(e) = publish(entry, &contents, existing.is_some()) {
                    if let Some(previous) = saved {
                        publish(&receipt, &previous, true)?;
                    } else {
                        fs::remove_file(receipt)?;
                    }
                    return Err(e);
                }
                Ok(Status::Enabled)
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn menu_registration_repairs_moved_images_and_preserves_foreign_entries() -> io::Result<()>
        {
            let root = tempfile::tempdir()?;
            let entry = root.path().join("applications/test.desktop");
            let run = |a, image| apply(a, &entry, root.path(), "Test", image);
            let first = "/home/user/My App %.AppImage";
            let second = "/home/user/移动.AppImage";
            assert_eq!(run(Action::Status, first)?, Status::Disabled);
            assert!(!entry.exists());
            assert_eq!(run(Action::Enable, first)?, Status::Enabled);
            assert!(
                fs::read_to_string(&entry)?.contains("Exec=\"/home/user/My App %%.AppImage\"\n")
            );
            assert_eq!(run(Action::Status, second)?, Status::NeedsRepair);
            assert_eq!(run(Action::Enable, second)?, Status::Enabled);
            assert_eq!(run(Action::Status, second)?, Status::Enabled);
            fs::remove_file(&entry)?;
            assert_eq!(run(Action::Status, second)?, Status::NeedsRepair);
            run(Action::Enable, second)?;
            run(Action::Remove, second)?;
            assert!(!entry.exists());
            run(Action::Enable, second)?;
            fs::write(&entry, "custom")?;
            for a in [Action::Enable, Action::Status, Action::Remove] {
                assert_eq!(run(a, second)?, Status::Conflict);
                assert_eq!(fs::read_to_string(&entry)?, "custom");
            }
            Ok(())
        }
    }
}
