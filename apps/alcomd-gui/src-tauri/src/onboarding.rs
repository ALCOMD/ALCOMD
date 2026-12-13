use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{Manager, WebviewWindow};
use uuid::Uuid;

const MAX_BYTES: u64 = 4096;
const FILE_NAME: &str = "onboarding.json";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
enum Step {
    Appearance,
    VrchatResources,
    Import,
    UnityHub,
    Directories,
    Finish,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Purpose {
    General,
    Vrchat,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingInstall {
    plan_id: Uuid,
    plan_fingerprint: String,
    operation_id: Option<Uuid>,
}

#[derive(Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Progress {
    completed: BTreeSet<Step>,
    purpose: Option<Purpose>,
    pending_install: Option<PendingInstall>,
}

impl Progress {
    fn validate(&self) -> io::Result<()> {
        let invalid_progress = self.purpose.is_none()
            && self
                .completed
                .iter()
                .any(|step| !matches!(step, Step::Appearance | Step::Finish));
        let invalid_install = self.pending_install.as_ref().is_some_and(|install| {
            install.plan_fingerprint.len() != 64
                || !install
                    .plan_fingerprint
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
        if invalid_progress || invalid_install {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid onboarding progress",
            ));
        }
        Ok(())
    }
}

fn read_progress(path: &Path) -> io::Result<Progress> {
    let mut input = match File::open(path) {
        Ok(file) => file.take(MAX_BYTES + 1),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Progress::default()),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "onboarding progress is too large",
        ));
    }
    let progress: Progress = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    progress.validate()?;
    Ok(progress)
}

fn write_progress(path: &Path, progress: &Progress) -> io::Result<()> {
    progress.validate()?;
    let parent = path
        .parent()
        .expect("onboarding file has a parent directory");
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(staged.as_file_mut(), progress)?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    Ok(())
}

fn reset_progress(path: &Path) -> io::Result<Progress> {
    match read_progress(path) {
        Ok(Progress {
            pending_install: Some(pending_install),
            ..
        }) => {
            let progress = Progress {
                pending_install: Some(pending_install),
                ..Progress::default()
            };
            // A reviewed installation may already have reached Core.
            write_progress(path, &progress)?;
            return Ok(progress);
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {}
        Err(error) => return Err(error),
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(Progress::default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Progress::default()),
        Err(error) => Err(error),
    }
}

#[cfg(all(windows, test))]
pub(crate) struct FixtureProfile(pub(crate) PathBuf);

fn progress_path(window: &WebviewWindow) -> Result<PathBuf, &'static str> {
    if window.label() != "main" {
        return Err("onboarding_unavailable");
    }
    #[cfg(all(windows, test))]
    if let Some(directory) = window.try_state::<FixtureProfile>() {
        return Ok(directory.0.join(FILE_NAME));
    }
    window
        .path()
        .app_config_dir()
        .map(|directory| directory.join(FILE_NAME))
        .map_err(|_| "onboarding_unavailable")
}

#[tauri::command]
pub(crate) async fn gui_onboarding_get(window: WebviewWindow) -> Result<Progress, &'static str> {
    let path = progress_path(&window)?;
    tauri::async_runtime::spawn_blocking(move || read_progress(&path))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or("onboarding_read_failed")
}

#[tauri::command]
pub(crate) async fn gui_onboarding_save(
    window: WebviewWindow,
    progress: Progress,
) -> Result<(), &'static str> {
    let path = progress_path(&window)?;
    tauri::async_runtime::spawn_blocking(move || write_progress(&path, &progress))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or("onboarding_save_failed")
}

#[tauri::command]
pub(crate) async fn gui_onboarding_reset(window: WebviewWindow) -> Result<Progress, &'static str> {
    let path = progress_path(&window)?;
    tauri::async_runtime::spawn_blocking(move || reset_progress(&path))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or("onboarding_reset_failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_reopens_and_atomically_replaces_previous_steps() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join(FILE_NAME);
        assert_eq!(read_progress(&path)?, Progress::default());
        let mut progress = Progress {
            completed: BTreeSet::from([Step::Appearance]),
            purpose: Some(Purpose::Vrchat),
            pending_install: None,
        };
        write_progress(&path, &progress)?;
        assert_eq!(read_progress(&path)?, progress);
        progress.completed.insert(Step::VrchatResources);
        write_progress(&path, &progress)?;
        assert_eq!(read_progress(&path)?, progress);
        assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn invalid_progress_cannot_be_persisted_or_treated_as_complete() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join(FILE_NAME);
        let progress = Progress {
            completed: BTreeSet::from([Step::Directories]),
            ..Progress::default()
        };
        assert!(write_progress(&path, &progress).is_err());
        assert!(!path.exists());
        fs::write(&path, b"{}")?;
        assert!(read_progress(&path).is_err());
        Ok(())
    }

    #[test]
    fn skipped_setup_finishes_without_a_project_purpose() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join(FILE_NAME);
        let progress = Progress {
            completed: BTreeSet::from([Step::Finish]),
            ..Progress::default()
        };
        write_progress(&path, &progress)?;
        assert_eq!(read_progress(&path)?, progress);
        Ok(())
    }

    #[test]
    fn reset_deletes_progress_and_is_idempotent() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join(FILE_NAME);
        write_progress(
            &path,
            &Progress {
                completed: BTreeSet::from([Step::Appearance]),
                purpose: Some(Purpose::General),
                pending_install: None,
            },
        )?;
        assert_eq!(reset_progress(&path)?, Progress::default());
        assert!(!path.exists());
        assert_eq!(reset_progress(&path)?, Progress::default());
        fs::write(&path, b"{")?;
        assert_eq!(reset_progress(&path)?, Progress::default());
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn reset_preserves_the_reviewed_installation_for_recovery() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join(FILE_NAME);
        let mut progress = Progress {
            completed: BTreeSet::from([Step::Appearance]),
            purpose: Some(Purpose::Vrchat),
            pending_install: Some(PendingInstall {
                plan_id: Uuid::new_v4(),
                plan_fingerprint: "a".repeat(64),
                operation_id: None,
            }),
        };
        write_progress(&path, &progress)?;
        progress.completed.clear();
        progress.purpose = None;
        assert_eq!(reset_progress(&path)?, progress);
        assert_eq!(read_progress(&path)?, progress);
        Ok(())
    }
}
