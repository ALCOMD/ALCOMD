use std::time::Duration;

use crate::Applications;

pub(super) const STARTUP_GRACE: Duration = Duration::from_secs(5);
pub(super) const DISCONNECTED_GRACE: Duration = Duration::from_secs(1);

/// This future is only polled with no connection handlers, and replaced when
/// the last handler ends. It never infers completion from one client's view.
pub(super) async fn wait(
    applications: &Applications,
    grace: Duration,
    installation_maintenance: bool,
) {
    tokio::time::sleep(grace).await;
    let mut reported_error = false;
    loop {
        let active_work = if installation_maintenance {
            // Independent backend work drains as part of the shutdown handshake.
            // Waiting for it here could prevent the backend receiving shutdown.
            applications
                .store
                .has_unfinished_non_extension_tasks()
                .await
                .map_err(|e| format!("{e:?}"))
        } else {
            match applications.m2.has_unfinished_operations().await {
                Ok(false) if alcomd_platform::local_cleanup::requested() => Ok(false),
                Ok(false)
                    if let Some(policy) = applications.product_updates.idle_policy().await =>
                {
                    Ok(policy)
                }
                Ok(false) => applications
                    .official_gui
                    .candidate_settings()
                    .await
                    .map(|config| config.settings.window.run_in_background)
                    .map_err(|error| format!("{error:?}")),
                Ok(true) => Ok(true),
                Err(e) => Err(e.to_string()),
            }
        };
        match active_work {
            Ok(false) => return,
            Ok(true) => reported_error = false,
            Err(error) if !reported_error => {
                eprintln!("Core idle shutdown could not read active work: {error}");
                reported_error = true;
            }
            Err(_) => {}
        }
        tokio::time::sleep(DISCONNECTED_GRACE).await;
    }
}
