#[path = "../common.rs"]
#[allow(dead_code)] // Shared helpers include representations used by individual manual categories.
mod common;
#[path = "../litedb.rs"]
mod litedb;
#[path = "../profile.rs"]
#[allow(dead_code)] // Category-specific readers share validation helpers.
mod profile;
#[path = "../selection.rs"]
mod selection;
#[path = "../selection_templates.rs"]
mod selection_templates;
#[path = "../templates.rs"]
mod templates;

use std::io;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use common::{ATTACHMENTS_LIMIT, Stage, file_summary, hex_digest};

// Windows fixtures share the operating-system user's named pipe.
#[cfg(all(test, windows))]
static SELECTION_IPC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Parser)]
#[command(name = "alcomd-importer", version, about)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Preview an audited category, or apply the exact confirmed selection.
    Select(selection::Arguments),
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let result = run(arguments.command);
    match result {
        Ok(value) => {
            if serde_json::to_writer(io::stdout().lock(), &value).is_err() {
                return ExitCode::FAILURE;
            }
            println!();
            ExitCode::SUCCESS
        }
        Err(error) => {
            if let Some(reason) = error.downcast_ref::<templates::UnsupportedTemplatePackages>() {
                eprintln!("{reason}");
            } else {
                eprintln!("The selected source could not be imported.");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> anyhow::Result<serde_json::Value> {
    #[cfg(windows)]
    alcomd_platform::ensure_windows_installation_available()?;
    match command {
        Command::Select(arguments) => selection::run(arguments),
    }
}
