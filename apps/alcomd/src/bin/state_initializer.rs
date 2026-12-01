//! One-time initialization of current product state, distributed only in bridge assets.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(version, about = "Initialize and verify current ALCOMD product state")]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize and atomically publish a new account state from an authenticated local request.
    Initialize(Request),
    /// Reopen and verify the committed state and receipt for the exact same request.
    Verify(Request),
}

#[derive(Args)]
struct Request {
    #[arg(long)]
    request: PathBuf,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let result = match Arguments::parse().command {
        Command::Initialize(request) => alcomd::initialize_state_request(&request.request).await?,
        Command::Verify(request) => alcomd::verify_state_request(&request.request).await?,
    };
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
