use alcomd_application::{DiscoveredNativeClient, StoreError};
use rusqlite::{Row, TransactionBehavior, params};

use crate::{StateStoreHandle, sqlite};

impl StateStoreHandle {
    /// Loads persisted native client registrations during Core startup.
    pub async fn list_discovered_native_clients(
        &self,
    ) -> Result<Vec<DiscoveredNativeClient>, StoreError> {
        self.request_worker(
            |connection| {
                let mut query = connection
                    .prepare(
                        "SELECT registration_id, executable_identity, display_name
                         FROM native_client_registrations ORDER BY registration_id",
                    )
                    .map_err(sqlite::store_failure)?;
                query
                    .query_map([], registration_from_row)
                    .map_err(sqlite::store_failure)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(sqlite::store_failure)
            },
            sqlite::unavailable,
        )
        .await
    }

    /// Returns the original registration or records this executable and its first declared name.
    pub async fn register_discovered_native_client(
        &self,
        executable_identity: &[u8],
        display_name: &str,
    ) -> Result<DiscoveredNativeClient, StoreError> {
        let executable_identity = executable_identity.to_owned();
        let display_name = display_name.to_owned();
        self.request_worker(
            move |connection| {
                let transaction = connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(sqlite::store_failure)?;
                let id = uuid::Uuid::new_v4().to_string();
                transaction
                    .execute(
                        "INSERT INTO native_client_registrations
                             (registration_id, executable_identity, display_name)
                         VALUES (?1, ?2, ?3) ON CONFLICT(executable_identity) DO NOTHING",
                        params![id, executable_identity, display_name],
                    )
                    .map_err(sqlite::store_failure)?;
                let registration = transaction
                    .query_row(
                        "SELECT registration_id, executable_identity, display_name
                         FROM native_client_registrations WHERE executable_identity = ?1",
                        [executable_identity],
                        registration_from_row,
                    )
                    .map_err(sqlite::store_failure)?;
                transaction.commit().map_err(sqlite::store_failure)?;
                Ok(registration)
            },
            sqlite::unavailable,
        )
        .await
    }
}

fn registration_from_row(row: &Row<'_>) -> rusqlite::Result<DiscoveredNativeClient> {
    Ok(DiscoveredNativeClient {
        id: row.get(0)?,
        executable_identity: row.get(1)?,
        display_name: row.get(2)?,
    })
}
