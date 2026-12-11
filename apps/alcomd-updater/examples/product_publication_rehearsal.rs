//! Verifies a publication rehearsal fixture using the production package verifier.

use std::path::PathBuf;

use alcomd_updater::{
    Channel,
    distribution::{Target, format_digest},
    product_update::{
        DownloadPreference, MAX_UPDATE_RESPONSE_BYTES, UpdateFormat, UpdateRequest, UpdateStream,
        select_update,
    },
    read_limited,
};
use anyhow::{Context, ensure};
use clap::Parser;

const REHEARSAL_PUBLIC_KEY: &str =
    "bed7d2ab668da3efad613998f06f7abf7875f3a6b7677a9f3ce947d77d7760a6";

#[derive(Parser)]
struct Arguments {
    #[arg(long, value_enum)]
    channel: Channel,
    #[arg(long, value_enum)]
    target: Target,
    #[arg(long, value_enum)]
    format: UpdateFormat,
    #[arg(long)]
    installed_version: semver::Version,
    #[arg(long)]
    catalog: PathBuf,
    #[arg(long)]
    asset: PathBuf,
}

fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    ensure!(
        option_env!("ALCOMD_RELEASE_PUBLIC_KEY_HEX") == Some(REHEARSAL_PUBLIC_KEY),
        "publication rehearsal requires the synthetic public key"
    );
    let bytes = read_limited(&arguments.catalog, MAX_UPDATE_RESPONSE_BYTES as u64)?;
    let offer = select_update(
        &bytes,
        &UpdateRequest {
            stream: UpdateStream {
                channel: arguments.channel,
                target: arguments.target,
                format: arguments.format,
            },
            installed_version: &arguments.installed_version,
            preference: DownloadPreference::OfficialOnly,
        },
    )?
    .context("no applicable release in the publication fixture")?;
    let package = offer.asset().verify_file(&arguments.asset)?;
    let report =
        serde_json::json!({ "version": offer.version(), "sha256": format_digest(&package.sha256) });
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}
