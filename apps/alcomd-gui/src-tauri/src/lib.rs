use alcomd_client::{AlcomdClient, ClientConfig, ClientError};
use alcomd_protocol::{ExtensionResult, RpcError};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

mod client_catalog;
mod desktop_associations;
mod desktop_links;
mod events;
mod onboarding;
mod picker_location;
mod portable_cli;
mod portable_menu;
mod repository_links;
mod rpc_clients;
mod unity_windows;
mod window_startup;
mod window_state;

static CLEANING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
async fn gui_clear_local_data_and_restart(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
    events: State<'_, events::EventsClient>,
    failure_message: String,
) -> Result<(), &'static str> {
    use std::sync::atomic::Ordering;
    #[cfg(all(windows, test))]
    if window.try_state::<onboarding::FixtureProfile>().is_some() {
        return Err("failed");
    }
    if window.label() != "main" || CLEANING.swap(true, Ordering::AcqRel) {
        return Err("busy");
    }
    let app = window.app_handle().clone();
    let worker = app.clone();
    let mut leases = Vec::new();
    let result = async {
        // Hold every pool slot until exit. A live call must finish before retry.
        for pool in [
            &state.reads,
            &state.work,
            &state.control,
            &state.repository,
            &state.extension_pages,
            &state.extension_sources,
        ] {
            pool.drain(&mut leases).await?;
        }
        events.disconnect().await;
        tauri::async_runtime::spawn_blocking(move || {
            alcomd_platform::local_cleanup::clear_after_disconnect(|| {
                // Release the browser profile only once all storage checks pass.
                for view in worker.webview_windows().into_values() {
                    view.destroy().map_err(std::io::Error::other)?;
                }
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !worker.webview_windows().is_empty() {
                    if std::time::Instant::now() >= until {
                        return Err(std::io::Error::other("Browser profile is still open"));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Ok(())
            })
        })
        .await
        .map_err(|_| "failed")?
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::WouldBlock {
                "busy"
            } else if error.kind() == std::io::ErrorKind::InvalidInput {
                "overlap"
            } else {
                "failed"
            }
        })
    }
    .await;
    if let Err(error) = result {
        CLEANING.store(false, Ordering::Release);
        if app.get_webview_window("main").is_none() {
            app.dialog().message(failure_message).blocking_show();
            app.exit(1);
        }
        return Err(error);
    }
    app.restart()
}

struct GuiClientState {
    exported_list: std::sync::Mutex<Option<String>>,
    reads: rpc_clients::ClientPool,
    work: rpc_clients::ClientPool,
    control: rpc_clients::ClientPool,
    repository: rpc_clients::ClientPool,
    extension_pages: rpc_clients::ClientPool,
    extension_sources: rpc_clients::ClientPool,
}

impl Default for GuiClientState {
    fn default() -> Self {
        Self {
            exported_list: Default::default(),
            reads: rpc_clients::ClientPool::new(4),
            work: rpc_clients::ClientPool::new(4),
            control: rpc_clients::ClientPool::new(2),
            // These contracts bind previews/sessions to a connection. Preserve
            // their affinity without serializing unrelated GUI commands.
            repository: rpc_clients::ClientPool::new(1),
            extension_pages: rpc_clients::ClientPool::new(1),
            extension_sources: rpc_clients::ClientPool::new(2),
        }
    }
}

#[tauri::command]
async fn gui_system_status(
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::SystemStatusResult, RpcError> {
    let mut client = state.control.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.system_status().await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_state_check(
    state: State<'_, GuiClientState>,
    idempotency_key: String,
) -> Result<alcomd_protocol::OperationAccepted, RpcError> {
    let mut client = state.control.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.state_check(idempotency_key).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_events_list(
    state: State<'_, GuiClientState>,
    after_sequence: u64,
    limit: Option<u32>,
) -> Result<alcomd_protocol::EventsListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.events_list(after_sequence, limit).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_logs_read(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::LogsReadParams,
) -> Result<alcomd_protocol::LogsReadResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.logs_read(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_operations_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::OperationsListParams,
) -> Result<alcomd_protocol::OperationsListResult, RpcError> {
    let mut client = state.control.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .operations_list(params.cursor, params.limit, params.active_only)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_operation_get(
    state: State<'_, GuiClientState>,
    operation_id: String,
    include_progress_items: bool,
) -> Result<alcomd_protocol::Operation, RpcError> {
    let mut client = state.control.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) if include_progress_items => {
            client.operation_get_with_items(operation_id).await
        }
        Some(client) => client.operation_get(operation_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_operation_cancel(
    state: State<'_, GuiClientState>,
    operation_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::OperationWriteResult, RpcError> {
    let mut client = state.control.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .operation_cancel(operation_id, expected_revision, idempotency_key)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[cfg(target_os = "macos")]
fn apply_macos_update_source(app: &tauri::AppHandle, source: alcomd_protocol::UpdateSource) {
    let Ok(origin) = tauri::Url::parse(env!("ALCOMD_PRODUCT_HOME")) else {
        return;
    };
    let channel = if env!("CARGO_PKG_VERSION").contains('-') {
        "beta"
    } else {
        "stable"
    };
    let path = format!("/api/v1/updates/sparkle/{channel}/");
    let (Ok(official), Ok(mirror)) = (
        origin.join(&format!("{path}official.xml")),
        origin.join(&format!("{path}mirror.xml")),
    ) else {
        return;
    };
    let _ = app.run_on_main_thread(move || {
        alcomd_platform::start_macos_updates(
            official.to_string(),
            mirror.to_string(),
            source == alcomd_protocol::UpdateSource::PreferMirror,
            source != alcomd_protocol::UpdateSource::OfficialOnly,
        );
    });
}

#[tauri::command]
async fn gui_settings_get(
    app: tauri::AppHandle,
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::SettingsGetResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.settings_get().await,
        None => return Err(daemon_unavailable()),
    };
    let settings = finish_call(&mut client, result)?;
    repository_links::accept_registration_preference(&app, settings.settings.integrations);
    #[cfg(target_os = "macos")]
    apply_macos_update_source(&app, settings.settings.update_source);

    Ok(settings)
}

#[tauri::command]
async fn gui_settings_update(
    app: tauri::AppHandle,
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::SettingsUpdateParams,
) -> Result<alcomd_protocol::SettingsGetResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.settings_update(params).await,
        None => return Err(daemon_unavailable()),
    };
    let settings = finish_call(&mut client, result)?;
    repository_links::accept_registration_preference(&app, settings.settings.integrations);
    #[cfg(target_os = "macos")]
    apply_macos_update_source(&app, settings.settings.update_source);

    Ok(settings)
}

#[tauri::command]
async fn gui_projects_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsListParams,
) -> Result<alcomd_protocol::ProjectsListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.projects_list_with_view(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_get(
    state: State<'_, GuiClientState>,
    project_id: String,
) -> Result<alcomd_protocol::ProjectResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_get(project_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_open_project_directory(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::DesktopOpenProjectDirectoryParams,
) -> Result<(), RpcError> {
    let mut connection = state.work.lock().await;
    connect_if_needed(&mut connection).await?;
    let result = connection
        .as_mut()
        .ok_or_else(daemon_unavailable)?
        .desktop_open_project_directory(params)
        .await;
    finish_call(&mut connection, result).map(|_| ())
}

#[tauri::command]
async fn gui_open_unity_hub_download(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::DesktopOpenUnityHubDownloadParams,
) -> Result<(), RpcError> {
    let mut connection = state.work.lock().await;
    connect_if_needed(&mut connection).await?;
    let result = connection
        .as_mut()
        .ok_or_else(daemon_unavailable)?
        .desktop_open_unity_hub_download(params)
        .await;
    finish_call(&mut connection, result).map(|_| ())
}

#[tauri::command]
async fn gui_unity_hub_open(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::UnityHubOpenParams,
) -> Result<alcomd_protocol::UnityHubOpenResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_hub_open(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

/// Native selection only. Core validates and persists the returned path.
fn picker_at_current_path<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    current_path: Option<&str>,
    kind: picker_location::SelectionKind,
) -> tauri_plugin_dialog::FileDialogBuilder<R> {
    let home = app.path().home_dir().ok();
    let location = picker_location::resolve_location(current_path, home.as_deref(), kind);
    let mut picker = app.dialog().file();
    if let Some(directory) = location.directory {
        picker =
            picker.set_directory(alcomd_platform::external_filesystem_path(&directory).as_ref());
    }
    if let Some(file_name) = location.file_name {
        picker = picker.set_file_name(file_name);
    }
    picker
}

#[tauri::command]
async fn gui_select_unity_hub(
    app: tauri::AppHandle,
    current_path: Option<String>,
) -> Result<Option<String>, RpcError> {
    let current_path = current_path.map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let current_path = current_path.map(|path| {
        if path.ends_with("Contents/MacOS/Unity Hub") {
            path.ancestors().nth(3).unwrap_or(&path).to_path_buf()
        } else {
            path
        }
    });
    let picker = picker_at_current_path(
        &app,
        current_path.as_deref().and_then(std::path::Path::to_str),
        picker_location::SelectionKind::File,
    );
    #[cfg(windows)]
    let picker = picker.add_filter("Executable", &["exe"]);
    #[cfg(target_os = "macos")]
    let picker = picker.add_filter("Application", &["app"]);
    picker
        .blocking_pick_file()
        .map(|selected| {
            selected
                .into_path()
                .ok()
                .and_then(|path| path.into_os_string().into_string().ok())
                .ok_or_else(|| RpcError::extension("file_selection_failed"))
        })
        .transpose()
}

#[tauri::command]
async fn gui_select_file(
    app: tauri::AppHandle,
    kind: String,
    current_path: Option<String>,
    extensions: Option<Vec<String>>,
) -> Result<Option<String>, RpcError> {
    let picker = picker_at_current_path(
        &app,
        current_path.as_deref(),
        picker_location::SelectionKind::File,
    );
    let picker = match kind.as_str() {
        "backupZip" => picker.add_filter("ZIP archive", &["zip"]),
        "repositoryManifest" => picker.add_filter("JSON manifest", &["json"]),
        "extensionPackage" => picker.add_filter("ALCOMD extension", &["alcomdextension"]),
        "extensionFile" => {
            let suffixes = extensions.as_deref().unwrap_or_default();
            if suffixes.is_empty() {
                picker
            } else if suffixes.len() <= 32
                && suffixes.iter().all(|suffix| {
                    (1..=64).contains(&suffix.len())
                        && suffix
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                })
            {
                let filters = suffixes.iter().map(String::as_str).collect::<Vec<_>>();
                picker.add_filter(filters.join(", "), &filters)
            } else {
                return Err(RpcError::invalid_request());
            }
        }
        "unityEditor" if cfg!(windows) => picker.add_filter("Executable", &["exe"]),
        "unityEditor" | "templateAttachment" => picker,
        _ => return Err(RpcError::invalid_request()),
    };
    picker
        .blocking_pick_file()
        .map(|path| {
            path.into_path()
                .ok()
                .and_then(|path| path.into_os_string().into_string().ok())
                .ok_or_else(|| RpcError::extension("file_selection_failed"))
        })
        .transpose()
}

#[tauri::command]
async fn gui_select_directory(
    app: tauri::AppHandle,
    current_path: Option<String>,
) -> Result<Option<String>, RpcError> {
    let selected = picker_at_current_path(
        &app,
        current_path.as_deref(),
        picker_location::SelectionKind::Directory,
    )
    .blocking_pick_folder();
    selected
        .map(|path| {
            let path = path
                .into_path()
                .map_err(|_| RpcError::extension("directory_selection_failed"))?;
            let canonical = std::fs::canonicalize(path)
                .map_err(|_| RpcError::extension("directory_selection_failed"))?;
            if !canonical.is_absolute()
                || !std::fs::metadata(&canonical)
                    .map(|metadata| metadata.is_dir())
                    .unwrap_or(false)
            {
                return Err(RpcError::extension("directory_selection_failed"));
            }
            canonical
                .into_os_string()
                .into_string()
                .map_err(|_| RpcError::extension("directory_selection_failed"))
        })
        .transpose()
}

fn repository_export_destination(mut path: std::path::PathBuf) -> Result<String, RpcError> {
    let extension = alcomd_protocol::REPOSITORY_CONFIGURATION_EXTENSION;
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
    {
        return Err(RpcError::extension("repository_list_extension_invalid"));
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| RpcError::extension("file_selection_failed"))
}

#[tauri::command]
async fn gui_select_repository_list_file(
    app: tauri::AppHandle,
    mode: String,
    current_path: Option<String>,
) -> Result<Option<String>, RpcError> {
    if mode == "save" {
        let extension = alcomd_protocol::REPOSITORY_CONFIGURATION_EXTENSION;
        let mut picker = picker_at_current_path(
            &app,
            current_path.as_deref(),
            picker_location::SelectionKind::File,
        )
        .add_filter("ALCOMD", &[extension]);
        if current_path.as_deref().is_none_or(str::is_empty) {
            picker = picker.set_file_name(format!("repositories.{extension}"));
        }
        return picker
            .blocking_save_file()
            .map(|selected| {
                let path = selected
                    .into_path()
                    .map_err(|_| RpcError::extension("file_selection_failed"))?;
                repository_export_destination(path)
            })
            .transpose();
    }
    select_local_file(
        app,
        &mode,
        None,
        current_path.as_deref(),
        "Repository lists (*.alcomdrepositories, *.alcomrepositories, *.txt)",
        &[
            alcomd_protocol::REPOSITORY_CONFIGURATION_EXTENSION,
            "alcomrepositories",
            "txt",
        ],
    )
}

#[tauri::command]
async fn gui_select_project_template_file(
    app: tauri::AppHandle,
    mode: String,
    file_name: Option<String>,
    current_path: Option<String>,
) -> Result<Option<String>, RpcError> {
    select_local_file(
        app,
        &mode,
        file_name.as_deref(),
        current_path.as_deref(),
        "Project templates (*.alcomdtemplate, *.alcomtemplate)",
        &["alcomdtemplate", "alcomtemplate"],
    )
}

fn select_local_file(
    app: tauri::AppHandle,
    mode: &str,
    file_name: Option<&str>,
    current_path: Option<&str>,
    filter: &str,
    extensions: &[&str],
) -> Result<Option<String>, RpcError> {
    // The existing save dialog cannot suppress its overwrite promise. Pick a parent
    // folder instead; the GUI supplies the reviewed new name and Core creates the file.
    let selected = match mode {
        "open" => picker_at_current_path(&app, current_path, picker_location::SelectionKind::File)
            .add_filter(filter, extensions)
            .blocking_pick_file(),
        "save" => picker_at_current_path(
            &app,
            current_path,
            picker_location::SelectionKind::Directory,
        )
        .blocking_pick_folder(),
        _ => return Err(RpcError::invalid_request()),
    };
    selected
        .map(|path| {
            path.into_path()
                .ok()
                .and_then(|path| {
                    if mode == "save" {
                        let name = file_name?;
                        if name.is_empty()
                            || name.chars().count() > 255
                            || name == "."
                            || name == ".."
                            || name.contains(['/', '\\', ':'])
                        {
                            return None;
                        }
                        path.join(name).into_os_string().into_string().ok()
                    } else {
                        path.into_os_string().into_string().ok()
                    }
                })
                .ok_or_else(|| RpcError::extension("file_selection_failed"))
        })
        .transpose()
}

#[tauri::command]
async fn gui_repository_list_import_inspect(
    state: State<'_, GuiClientState>,
    path: String,
) -> Result<alcomd_protocol::RepositoryListInspection, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_list_import_inspect(path).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_import_preview(
    params: alcomd_protocol::RepositoryListImportPreviewParams,
) -> Result<alcomd_protocol::RepositoryListImportPreview, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_list_import_preview(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_import_list_packages(
    params: alcomd_protocol::RepositoryListImportPackagesParams,
) -> Result<alcomd_protocol::RepositoryListImportPackagesResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_list_import_list_packages(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_import_apply(
    params: alcomd_protocol::RepositoryListImportParams,
) -> Result<alcomd_protocol::RepositoryListImportResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_list_import_apply(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_import_cancel(
    params: alcomd_protocol::RepositoryListCancelParams,
) -> Result<alcomd_protocol::RepositoryListCancelResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_list_import_cancel(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_preview_export(
    state: State<'_, GuiClientState>,
    include_intrinsic: Option<bool>,
    repository_ids: Option<Vec<String>>,
) -> Result<alcomd_protocol::RepositoryListPreview, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_configuration_preview_export(
                    alcomd_protocol::RepositoryListPreviewParams {
                        include_intrinsic: include_intrinsic.unwrap_or_default(),
                        repository_ids,
                    },
                )
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_list_export_file(
    state: State<'_, GuiClientState>,
    destination_file: String,
    expected_fingerprint: String,
    include_intrinsic: Option<bool>,
    repository_ids: Option<Vec<String>>,
    idempotency_key: String,
    confirm: bool,
) -> Result<alcomd_protocol::RepositoryListExportResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_configuration_export_file(alcomd_protocol::RepositoryListExportParams {
                    destination_file: destination_file.clone(),
                    expected_fingerprint,
                    include_intrinsic: include_intrinsic.unwrap_or_default(),
                    repository_ids,
                    idempotency_key,
                    confirm,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    let saved = finish_call(&mut client, result)?;
    *state
        .exported_list
        .lock()
        .map_err(|_| daemon_unavailable())? = Some(destination_file);
    Ok(saved)
}

#[tauri::command]
fn gui_open_export_directory(
    state: State<'_, GuiClientState>,
    path: String,
) -> Result<(), RpcError> {
    use alcomd_platform::desktop::{DesktopDriver, SystemDesktop};
    if state
        .exported_list
        .lock()
        .map_err(|_| daemon_unavailable())?
        .as_ref()
        != Some(&path)
    {
        return Err(RpcError::invalid_request());
    }
    let parent = std::path::Path::new(&path)
        .parent()
        .ok_or_else(RpcError::invalid_request)?;
    SystemDesktop
        .open_directory(parent)
        .map_err(|_| RpcError::extension("directory_open_failed"))
}

#[tauri::command]
async fn gui_project_plan_copy(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsPlanCopyParams,
) -> Result<alcomd_protocol::ProjectsPlanCopyResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_plan_copy(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_apply_copy(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsApplyCopyParams,
) -> Result<alcomd_protocol::ProjectsApplyCopyResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_apply_copy(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_plan_delete_directory(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsPlanDeleteDirectoryParams,
) -> Result<alcomd_protocol::ProjectsPlanDeleteDirectoryResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_plan_delete_directory(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_apply_delete_directory(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsApplyDeleteDirectoryParams,
) -> Result<alcomd_protocol::ProjectsApplyDeleteDirectoryResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_apply_delete_directory(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_plan_unity_migration(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsPlanUnityMigrationParams,
) -> Result<alcomd_protocol::ProjectsPlanUnityMigrationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_plan_unity_migration(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_apply_unity_migration(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsApplyUnityMigrationParams,
) -> Result<alcomd_protocol::ProjectsApplyUnityMigrationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_apply_unity_migration(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[cfg(any(windows, test))]
fn validated_registered_project_root(root_path: &str) -> Result<std::path::PathBuf, RpcError> {
    let registered = std::path::Path::new(root_path);
    if !registered.is_absolute() {
        return Err(RpcError::extension("project_directory_missing"));
    }
    let metadata = std::fs::metadata(registered).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            RpcError::extension("project_directory_missing")
        } else {
            RpcError::extension("project_directory_open_failed")
        }
    })?;
    if !metadata.is_dir() {
        return Err(RpcError::extension("project_directory_not_directory"));
    }
    std::fs::canonicalize(registered)
        .map_err(|_| RpcError::extension("project_directory_open_failed"))
}

#[tauri::command]
async fn gui_project_register(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectRegisterParams,
) -> Result<alcomd_protocol::ProjectWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_register(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_projects_refresh_all(
    params: alcomd_protocol::ProjectRefreshAllParams,
) -> Result<alcomd_protocol::ProjectRefreshAllResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.projects_refresh_all(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_initialize_vpm(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectMutationParams,
) -> Result<alcomd_protocol::ProjectWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_initialize_vpm(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_set_favorite(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectSetFavoriteParams,
) -> Result<alcomd_protocol::ProjectWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_set_favorite(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_unregister(
    state: State<'_, GuiClientState>,
    project_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::ProjectUnregisterResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .project_unregister(project_id, expected_revision, idempotency_key)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repositories_inspect(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RepositoryInspectParams,
) -> Result<alcomd_protocol::RepositoryInspectResult, RpcError> {
    let mut client = state.repository.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_inspect_with_credentials(params.source, params.credentials)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repositories_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RegistryListParams,
) -> Result<alcomd_protocol::RepositoriesListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repositories_list(params.cursor, params.limit).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_get(
    state: State<'_, GuiClientState>,
    repository_id: String,
) -> Result<alcomd_protocol::RepositoryResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_get(repository_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_packages(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RepositoryPackagesParams,
) -> Result<alcomd_protocol::RepositoryPackagesResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_list_packages(params.repository_id, params.cursor, params.limit)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
fn gui_open_package_link(url: String) -> Result<(), RpcError> {
    validate_package_link_expectation(&url)?;
    open::that(url).map_err(|_| RpcError::extension("package_link_open_failed"))
}

fn validate_package_link_expectation(url: &str) -> Result<(), RpcError> {
    let remainder = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| RpcError::extension("package_link_invalid"))?;
    let authority = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    if url.len() > 2_048
        || authority.is_empty()
        || authority.contains(['@', '\\'])
        || url
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err(RpcError::extension("package_link_invalid"));
    }
    Ok(())
}

#[tauri::command]
async fn gui_repository_register(
    state: State<'_, GuiClientState>,
    preview_id: String,
    idempotency_key: String,
) -> Result<alcomd_protocol::RepositoryWriteResult, RpcError> {
    let mut client = state.repository.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_register(preview_id, idempotency_key)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_set_credentials(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RepositorySetCredentialsParams,
) -> Result<alcomd_protocol::RepositoryWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_set_credentials(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_move(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RepositoryMoveParams,
) -> Result<alcomd_protocol::RepositoryMoveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_move(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_set_display_name(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::RepositorySetDisplayNameParams,
) -> Result<alcomd_protocol::RepositoryWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repository_set_display_name(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_refresh(
    repository_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::RepositoryWriteResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_refresh(repository_id, expected_revision, idempotency_key)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repositories_refresh_all(
    params: alcomd_protocol::RepositoryRefreshAllParams,
) -> Result<alcomd_protocol::RepositoryRefreshAllResult, RpcError> {
    let mut client = None;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.repositories_refresh_all(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_repository_unregister(
    state: State<'_, GuiClientState>,
    repository_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::RepositoryUnregisterResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .repository_unregister(repository_id, expected_revision, idempotency_key)
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_install(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanInstallParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_install(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_remove(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanRemoveParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_remove(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_upgrade(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanUpgradeParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_upgrade(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_downgrade(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanDowngradeParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_downgrade(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_resolve(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanResolveParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_resolve(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_reinstall(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanReinstallParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_reinstall(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_query_project_candidates(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectCandidateRequest,
) -> Result<alcomd_protocol::ProjectCandidatePage, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_query_project_candidates(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_plan_bulk(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackagePlanBulkParams,
) -> Result<alcomd_protocol::PackagePlan, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_plan_bulk(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_user_packages_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::UserPackagesListParams,
) -> Result<alcomd_protocol::UserPackagesListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.user_packages_list(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_user_package_get(
    state: State<'_, GuiClientState>,
    user_package_id: String,
) -> Result<alcomd_protocol::UserPackageResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .user_package_get(alcomd_protocol::UserPackageGetParams { user_package_id })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_user_package_register(
    state: State<'_, GuiClientState>,
    source_path: String,
    idempotency_key: String,
) -> Result<alcomd_protocol::UserPackageWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .user_package_register(alcomd_protocol::UserPackageRegisterParams {
                    source_path,
                    idempotency_key,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_user_package_refresh(
    state: State<'_, GuiClientState>,
    user_package_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::UserPackageWriteResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .user_package_refresh(alcomd_protocol::UserPackageMutationParams {
                    user_package_id,
                    expected_revision,
                    idempotency_key,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_user_package_unregister(
    state: State<'_, GuiClientState>,
    user_package_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::UserPackageUnregisterResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .user_package_unregister(alcomd_protocol::UserPackageMutationParams {
                    user_package_id,
                    expected_revision,
                    idempotency_key,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_package_apply_plan(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::PackageApplyPlanParams,
) -> Result<alcomd_protocol::PackageApplyPlanResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.package_apply_plan(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_installations_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::UnityInstallationsListParams,
) -> Result<alcomd_protocol::UnityInstallationsListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_installations_list(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_installation_get(
    state: State<'_, GuiClientState>,
    installation_id: String,
) -> Result<alcomd_protocol::UnityInstallationResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_installation_get(installation_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_installation_register(
    state: State<'_, GuiClientState>,
    executable_path: String,
    idempotency_key: String,
) -> Result<alcomd_protocol::UnityInstallationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .unity_installation_register(alcomd_protocol::UnityInstallationRegisterParams {
                    executable_path,
                    idempotency_key,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_installation_remove(
    state: State<'_, GuiClientState>,
    installation_id: String,
    expected_revision: u64,
    idempotency_key: String,
) -> Result<alcomd_protocol::UnityInstallationRemoveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => {
            client
                .unity_installation_remove(alcomd_protocol::UnityInstallationRemoveParams {
                    installation_id,
                    expected_revision,
                    idempotency_key,
                })
                .await
        }
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_installations_refresh(
    state: State<'_, GuiClientState>,
    idempotency_key: String,
) -> Result<alcomd_protocol::UnityInstallationsListResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_installations_refresh(idempotency_key).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_project_launch_config_get(
    state: State<'_, GuiClientState>,
    project_id: String,
) -> Result<alcomd_protocol::ProjectUnityLaunchConfigResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_project_launch_config_get(project_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_project_launch_config_set(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectUnityLaunchConfigSetParams,
) -> Result<alcomd_protocol::ProjectUnityLaunchConfigMutationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_project_launch_config_set(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_project_launch_config_clear(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectUnityLaunchConfigClearParams,
) -> Result<alcomd_protocol::ProjectUnityLaunchConfigMutationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_project_launch_config_clear(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_launch_options(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::UnityLaunchOptionsParams,
) -> Result<alcomd_protocol::UnityLaunchOptionsResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_get_launch_options(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_writer_state(
    state: State<'_, GuiClientState>,
    project_id: String,
) -> Result<alcomd_protocol::UnityWriterState, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_get_writer_state(project_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_unity_launch(
    state: State<'_, GuiClientState>,
    windows: State<'_, unity_windows::UnityWindows>,
    params: alcomd_protocol::UnityLaunchParams,
) -> Result<alcomd_protocol::UnityLaunchResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.unity_launch(params).await,
        None => return Err(daemon_unavailable()),
    };
    let result = finish_call(&mut client, result);
    windows.refresh();
    result
}

#[tauri::command]
async fn gui_projects_create(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectsCreateParams,
) -> Result<alcomd_protocol::ProjectsCreateResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.projects_create(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_inventory(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectInventoryParams,
) -> Result<alcomd_protocol::ProjectInventoryResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.get_project_inventory(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_template_get(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplateGetParams,
) -> Result<alcomd_protocol::ProjectTemplateGetResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.template_get(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_template_edit(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplateEditParams,
) -> Result<alcomd_protocol::ProjectTemplatesSaveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.template_edit(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_templates_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplatesListParams,
) -> Result<alcomd_protocol::ProjectTemplatesListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_templates_list(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_templates_save(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplatesSaveParams,
) -> Result<alcomd_protocol::ProjectTemplatesSaveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_templates_save(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_templates_export(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplatesExportParams,
) -> Result<alcomd_protocol::ProjectTemplatesSaveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_templates_export(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
fn gui_open_store_updates(window: tauri::WebviewWindow) -> Result<(), RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    #[cfg(windows)]
    if alcomd_platform::windows_in_store_package().unwrap_or(false) {
        return open::that("ms-windows-store://downloadsandupdates")
            .map_err(|_| daemon_unavailable());
    }
    Err(RpcError::permission_denied())
}

#[tauri::command]
async fn gui_product_update_cancel(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.product_update_cancel().await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_product_update_check(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.product_update_check().await,
        None => return Err(daemon_unavailable()),
    };
    let status = finish_call(&mut client, result)?;
    drop(client);
    #[cfg(target_os = "macos")]
    if status == alcomd_protocol::ProductUpdateStatus::MacosBundle {
        let (sent, mut checked) = tauri::async_runtime::channel(1);
        window
            .run_on_main_thread(move || {
                let _ = sent.try_send(alcomd_platform::check_macos_updates());
            })
            .map_err(|_| daemon_unavailable())?;
        if checked.recv().await != Some(true) {
            return Err(daemon_unavailable());
        }
    }
    Ok(status)
}

#[tauri::command]
async fn gui_product_update_download(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProductUpdateDownloadParams,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.product_update_download(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_product_update_install(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProductUpdateInstallParams,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.product_update_install(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_product_update_open_downloads(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    use alcomd_protocol::ProductUpdateStatus;
    let status = read_product_update_status(&window, &state).await?;
    if !matches!(status, ProductUpdateStatus::MacosBundle) {
        return Err(RpcError::permission_denied());
    }
    open::that(env!("ALCOMD_PRODUCT_HOME")).map_err(|_| daemon_unavailable())?;
    Ok(status)
}

async fn read_product_update_status(
    window: &tauri::WebviewWindow,
    state: &GuiClientState,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.product_update_status().await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_product_update_status(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
) -> Result<alcomd_protocol::ProductUpdateStatus, RpcError> {
    let status = read_product_update_status(&window, &state).await?;
    #[cfg(target_os = "linux")]
    if status == alcomd_protocol::ProductUpdateStatus::Restarting {
        window.app_handle().exit(0);
    }
    Ok(status)
}

#[tauri::command]
async fn gui_import_preview(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ImportPreviewParams,
) -> Result<alcomd_protocol::ImportPreviewResult, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.import_preview(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_import_apply(
    window: tauri::WebviewWindow,
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ImportApplyParams,
) -> Result<alcomd_protocol::ImportApplyResult, RpcError> {
    if window.label() != "main" {
        return Err(RpcError::permission_denied());
    }
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.import_apply(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_project_templates_remove(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ProjectTemplatesRemoveParams,
) -> Result<alcomd_protocol::ProjectTemplatesRemoveResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.project_templates_remove(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_backup_create(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::BackupCreateParams,
) -> Result<alcomd_protocol::OperationAccepted, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.backup_create(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_backup_create_defaults(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::BackupCreateDefaultsParams,
) -> Result<alcomd_protocol::BackupCreateDefaultsResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.backup_create_defaults(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_backup_restore_defaults(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::BackupRestoreDefaultsParams,
) -> Result<alcomd_protocol::BackupRestoreDefaultsResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.backup_restore_defaults(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_backup_restore(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::BackupRestoreParams,
) -> Result<alcomd_protocol::OperationAccepted, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.backup_restore(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extensions_list(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionsListParams,
) -> Result<alcomd_protocol::ExtensionsListResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extensions_list(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_get(
    state: State<'_, GuiClientState>,
    extension_id: String,
) -> Result<ExtensionResult, RpcError> {
    let mut client = state.reads.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_get(extension_id).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

// Preparation uses a separate bounded pool so ordinary reads/control stay available.
#[tauri::command]
async fn gui_extension_inspect_source(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionInspectSourceParams,
) -> Result<alcomd_protocol::ExtensionSourcePreview, RpcError> {
    let mut client = state.extension_sources.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_inspect_source(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_plan_install_from_source(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPlanInstallFromSourceParams,
) -> Result<alcomd_protocol::ExtensionPlanResult, RpcError> {
    let mut client = state.extension_sources.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_plan_install_from_source(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_plan_install(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPlanInstallParams,
) -> Result<alcomd_protocol::ExtensionPlanResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_plan_install(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_install(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionInstallParams,
) -> Result<alcomd_protocol::ExtensionOperationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_install(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_update(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionUpdateParams,
) -> Result<alcomd_protocol::ExtensionOperationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_update(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_apply_install(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionInstallApplyParams,
) -> Result<alcomd_protocol::ExtensionOperationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_apply_install(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_enable(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionEnableParams,
) -> Result<ExtensionResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_enable(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_disable(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionLifecycleParams,
) -> Result<ExtensionResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_disable(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_plan_uninstall(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPlanUninstallParams,
) -> Result<alcomd_protocol::ExtensionPlanResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_plan_uninstall(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_apply_uninstall(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionApplyParams,
) -> Result<alcomd_protocol::ExtensionOperationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_apply_uninstall(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_apply_update(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionInstallApplyParams,
) -> Result<alcomd_protocol::ExtensionOperationResult, RpcError> {
    let mut client = state.work.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_apply_update(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_check_update(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionIdParams,
) -> Result<alcomd_protocol::ExtensionSourcePreview, RpcError> {
    let mut client = state.extension_sources.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_check_update(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_pages_close(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPagesCloseParams,
) -> Result<alcomd_protocol::ExtensionPagesCloseResult, RpcError> {
    let mut client = state.extension_pages.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_pages_close(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_pages_dispatch(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPagesDispatchParams,
) -> Result<alcomd_protocol::ExtensionPageResult, RpcError> {
    let mut client = state.extension_pages.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_pages_dispatch(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_pages_open(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPagesOpenParams,
) -> Result<alcomd_protocol::ExtensionPageResult, RpcError> {
    let mut client = state.extension_pages.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_pages_open(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_pages_refresh(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPagesRefreshParams,
) -> Result<alcomd_protocol::ExtensionPageResult, RpcError> {
    let mut client = state.extension_pages.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_pages_refresh(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

#[tauri::command]
async fn gui_extension_plan_update(
    state: State<'_, GuiClientState>,
    params: alcomd_protocol::ExtensionPlanUpdateParams,
) -> Result<alcomd_protocol::ExtensionPlanResult, RpcError> {
    let mut client = state.extension_sources.lock().await;
    connect_if_needed(&mut client).await?;
    let result = match client.as_mut() {
        Some(client) => client.extension_plan_update(params).await,
        None => return Err(daemon_unavailable()),
    };
    finish_call(&mut client, result)
}

fn gui_client_config() -> ClientConfig {
    let config = ClientConfig::for_application().with_client_name(env!("CARGO_PKG_NAME"));
    #[cfg(test)]
    let config = config.without_daemon_start();
    config
}

async fn connect_if_needed(client: &mut Option<AlcomdClient>) -> Result<(), RpcError> {
    if CLEANING.load(std::sync::atomic::Ordering::Acquire) {
        return Err(daemon_unavailable());
    }
    if client.is_none() {
        *client = Some(
            AlcomdClient::connect(gui_client_config())
                .await
                .map_err(|error| {
                    rpc_clients::invalidate_connections();
                    client_error(error)
                })?,
        );
    }
    Ok(())
}

fn finish_call<T>(
    client: &mut Option<AlcomdClient>,
    result: Result<T, ClientError>,
) -> Result<T, RpcError> {
    match result {
        Ok(value) => Ok(value),
        Err(ClientError::Remote(error)) => Err(error),
        Err(error) => {
            rpc_clients::invalidate_connections();
            *client = None;
            Err(client_error(error))
        }
    }
}

fn client_error(error: ClientError) -> RpcError {
    if let Some((code, message)) = error.startup_diagnostic() {
        return RpcError {
            code: code.into(),
            message: message.into(),
            diagnostic_id: None,
            data: None,
        };
    }
    match error {
        ClientError::Remote(error) => error,
        ClientError::WriteOutcomeUnknown => {
            RpcError::extension(alcomd_client::WRITE_OUTCOME_UNKNOWN)
        }
        _ => daemon_unavailable(),
    }
}

fn daemon_unavailable() -> RpcError {
    RpcError::extension("daemon_unavailable")
}

/// Starts the official ALCOMD GUI shell.
///
/// Business logic must remain in `alcomd-core`; this process is only a client and UI host.
pub fn run() {
    #[cfg(windows)]
    {
        let packaged = match std::env::current_exe()
            .and_then(|entry| alcomd_platform::windows_managed_installation(&entry))
        {
            Ok(Some((channel, machine))) => {
                if alcomd_platform::windows_require_clear_installation(channel, machine, true)
                    .is_err()
                {
                    return;
                }
                channel == alcomd_platform::WindowsInstallChannel::Msix
            }
            Ok(None) => false,
            Err(_) => {
                let _ = alcomd_platform::windows_show_install_conflict(&[]);
                return;
            }
        };
        if !packaged {
            alcomd_platform::set_current_process_app_user_model_id(env!("ALCOMD_WINDOWS_AUMID"))
                .expect("failed to initialize Windows application identity");
        }
    }

    let builder = tauri::Builder::default()
        .manage(desktop_links::DesktopLinks::from_arguments())
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            desktop_links::forward_arguments(app, arguments);
        }));
    #[cfg(any(windows, target_os = "linux"))]
    let builder = builder.plugin(tauri_plugin_deep_link::init());
    run_window(builder, tauri::generate_context!());
}

fn run_window(builder: tauri::Builder<tauri::Wry>, context: tauri::Context<tauri::Wry>) {
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(window_startup::WindowStartup::default())
        .setup(|app| {
            window_startup::watch(app.handle().clone());
            #[cfg(windows)]
            {
                let app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    alcomd_platform::wait_for_windows_maintenance().await;
                    app.exit(0);
                });
            }
            Ok(())
        })
        .manage(repository_links::AssociationRegistration::default())
        .manage(GuiClientState::default())
        .manage(events::EventsClient::default())
        .manage(unity_windows::UnityWindows::default())
        .on_page_load(|view, payload| {
            events::on_page_load(view, payload);
            if view.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
            {
                view.state::<unity_windows::UnityWindows>().reset();
            }
        })
        .manage(window_state::WindowStateController::default())
        .on_window_event(|window, event| {
            window_state::on_window_event(window, event);
            events::on_window_event(window, event);
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.state::<unity_windows::UnityWindows>().reset();
            }
        })
        .invoke_handler(tauri::generate_handler![
            window_startup::gui_reveal_main_window,
            onboarding::gui_onboarding_get,
            onboarding::gui_onboarding_save,
            onboarding::gui_onboarding_reset,
            gui_clear_local_data_and_restart,
            desktop_links::gui_take_desktop_link,
            desktop_associations::gui_desktop_associations,
            desktop_associations::gui_open_default_apps_settings,
            desktop_associations::gui_refresh_desktop_associations,
            portable_cli::gui_portable_cli,
            portable_menu::gui_portable_menu,
            gui_open_store_updates,
            gui_product_update_cancel,
            gui_product_update_check,
            gui_product_update_download,
            gui_product_update_install,
            gui_product_update_open_downloads,
            gui_product_update_status,
            gui_import_preview,
            gui_import_apply,
            window_state::gui_window_state_configure,
            gui_system_status,
            gui_state_check,
            gui_operations_list,
            gui_logs_read,
            gui_events_list,
            gui_operation_get,
            gui_operation_cancel,
            gui_settings_get,
            client_catalog::gui_client_catalog_list,
            gui_settings_update,
            events::gui_events_start,
            events::gui_events_ack,
            events::gui_events_cancel,
            gui_projects_list,
            gui_project_get,
            gui_open_project_directory,
            gui_select_directory,
            gui_select_repository_list_file,
            gui_select_project_template_file,
            gui_repository_list_import_inspect,
            gui_repository_list_import_preview,
            gui_repository_list_import_list_packages,
            gui_repository_list_import_apply,
            gui_repository_list_import_cancel,
            gui_repository_list_preview_export,
            gui_repository_list_export_file,
            gui_open_export_directory,
            gui_select_unity_hub,
            gui_unity_hub_open,
            gui_open_unity_hub_download,
            gui_project_plan_copy,
            gui_project_apply_copy,
            gui_project_plan_delete_directory,
            gui_project_apply_delete_directory,
            gui_select_file,
            gui_project_plan_unity_migration,
            gui_project_apply_unity_migration,
            gui_project_register,
            gui_projects_refresh_all,
            gui_project_initialize_vpm,
            gui_project_set_favorite,
            gui_project_unregister,
            gui_repositories_inspect,
            gui_repositories_list,
            gui_repository_get,
            gui_repository_packages,
            gui_open_package_link,
            gui_repository_register,
            gui_repository_set_credentials,
            gui_repository_move,
            gui_repository_set_display_name,
            gui_repository_refresh,
            gui_repositories_refresh_all,
            gui_repository_unregister,
            gui_package_plan_install,
            gui_package_plan_remove,
            gui_package_plan_upgrade,
            gui_package_plan_downgrade,
            gui_package_plan_resolve,
            gui_package_plan_reinstall,
            gui_package_plan_bulk,
            gui_package_query_project_candidates,
            gui_package_apply_plan,
            gui_user_packages_list,
            gui_user_package_get,
            gui_user_package_register,
            gui_user_package_refresh,
            gui_user_package_unregister,
            gui_unity_installations_list,
            gui_unity_installation_get,
            gui_unity_installation_register,
            gui_unity_installation_remove,
            gui_unity_installations_refresh,
            gui_unity_project_launch_config_get,
            gui_unity_project_launch_config_set,
            gui_unity_project_launch_config_clear,
            gui_unity_writer_state,
            gui_unity_launch_options,
            gui_unity_launch,
            unity_windows::gui_unity_windows_start,
            unity_windows::gui_unity_windows_next,
            unity_windows::gui_unity_windows_stop,
            unity_windows::gui_focus_project_unity,
            gui_projects_create,
            gui_project_templates_list,
            gui_project_inventory,
            gui_project_template_get,
            gui_project_template_edit,
            gui_project_templates_save,
            gui_project_templates_export,
            gui_project_templates_remove,
            gui_backup_create,
            gui_backup_create_defaults,
            gui_backup_restore_defaults,
            gui_backup_restore,
            gui_extensions_list,
            gui_extension_get,
            gui_extension_plan_install,
            gui_extension_inspect_source,
            gui_extension_plan_install_from_source,
            gui_extension_install,
            gui_extension_update,
            gui_extension_apply_install,
            gui_extension_enable,
            gui_extension_disable,
            gui_extension_plan_uninstall,
            gui_extension_apply_uninstall,
            gui_extension_apply_update,
            gui_extension_check_update,
            gui_extension_pages_close,
            gui_extension_pages_dispatch,
            gui_extension_pages_open,
            gui_extension_pages_refresh,
            gui_extension_plan_update
        ])
        .build(context)
        .expect("failed to build alcomd-gui")
        .run(|_app, _event| {
            if let tauri::RunEvent::ExitRequested {
                code: None,
                ref api,
                ..
            } = _event
                && CLEANING.load(std::sync::atomic::Ordering::Acquire)
            {
                api.prevent_exit();
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                desktop_links::forward(_app, urls.into_iter().map(|url| url.to_string()));
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn repository_save_picker_requires_a_native_file_name() {
        for (name, expected) in [
            ("my list", "my list.alcomdrepositories"),
            ("my list.ALCOMDREPOSITORIES", "my list.ALCOMDREPOSITORIES"),
        ] {
            assert_eq!(
                super::repository_export_destination(name.into()).expect("valid name"),
                expected
            );
        }
        assert!(super::repository_export_destination("existing.txt".into()).is_err());
    }

    use super::{
        client_error, validate_package_link_expectation, validated_registered_project_root,
    };
    use alcomd_client::{ClientError, CoreStartupFailure};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn core_startup_errors_keep_their_distinct_display_codes() {
        for (error, code) in [
            (
                ClientError::StartupRejected(CoreStartupFailure::DataSchemaUnsupported),
                "data_schema_unsupported",
            ),
            (
                ClientError::StartupRejected(CoreStartupFailure::StoreUnavailable),
                "store_unavailable",
            ),
            (ClientError::StartTimeout, "daemon_start_timeout"),
            (ClientError::DaemonExited, "core_exited"),
            (ClientError::DaemonPathUnavailable, "core_launch_failed"),
            (
                ClientError::StartupRejected(CoreStartupFailure::DataLayout),
                "data_layout_invalid",
            ),
            (
                ClientError::StartupRejected(CoreStartupFailure::Extensions),
                "core_extensions_failed",
            ),
        ] {
            assert_eq!(client_error(error).code, code);
        }
    }

    fn unique_test_path(name: &str) -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        std::env::temp_dir().join(format!("alcomd-gui-{name}-{}-{nonce}", std::process::id()))
    }

    #[test]
    fn registered_project_root_must_exist_and_be_a_directory() {
        let directory = unique_test_path("directory");
        fs::create_dir(&directory).expect("create test directory");
        let resolved = validated_registered_project_root(
            directory.to_str().expect("test path must be Unicode"),
        )
        .expect("existing directory should resolve");
        assert!(resolved.is_absolute());

        let file = directory.join("not-a-directory");
        fs::write(&file, b"fixture").expect("create test file");
        let error =
            validated_registered_project_root(file.to_str().expect("test path must be Unicode"))
                .expect_err("regular file must be rejected");
        assert_eq!(error.code, "project_directory_not_directory");

        fs::remove_file(file).expect("remove test file");
        fs::remove_dir(directory).expect("remove test directory");
    }

    #[test]
    fn missing_and_relative_registered_roots_fail_closed() {
        let missing = unique_test_path("missing");
        let error =
            validated_registered_project_root(missing.to_str().expect("test path must be Unicode"))
                .expect_err("missing directory must fail");
        assert_eq!(error.code, "project_directory_missing");

        let error = validated_registered_project_root("relative-project")
            .expect_err("relative path must fail");
        assert_eq!(error.code, "project_directory_missing");
    }

    #[test]
    fn package_link_expectation_is_closed_to_sanitized_http_urls() {
        assert!(
            validate_package_link_expectation("https://example.invalid/docs?q=1#intro").is_ok()
        );
        assert!(validate_package_link_expectation("http://example.invalid/changelog").is_ok());
        assert!(validate_package_link_expectation("file:///tmp/secret").is_err());
        assert!(validate_package_link_expectation("https://user@example.invalid/docs").is_err());
        assert!(validate_package_link_expectation("https://").is_err());
    }
}
