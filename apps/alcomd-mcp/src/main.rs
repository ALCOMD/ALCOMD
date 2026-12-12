use clap::{Parser, Subcommand};

/// MCP protocol adapter for ALCOMD.
#[derive(Debug, Parser)]
#[command(name = "alcomd-mcp", version, about)]
struct Arguments {
    /// Connect only to an already running Core.
    #[arg(long, global = true)]
    no_start_daemon: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run over standard input and output.
    Stdio,
    /// Launch a trusted client with ALCOMD_MCP_BEARER_TOKEN for this account's listener.
    Connect {
        /// Port printed by the running serve or serve-https command.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        port: u16,
        /// Client executable and arguments after --. The credential is never an argument.
        #[arg(last = true, required = true, num_args = 1..)]
        client: Vec<std::ffi::OsString>,
    },
    /// Run the stateless Streamable HTTP adapter.
    Serve {
        /// Loopback port. Zero means dynamically assigned.
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
    /// Serve Streamable HTTP over TLS with the supplied localhost certificate.
    ServeHttps {
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        port: u16,
        #[arg(long)]
        tls_cert: std::path::PathBuf,
        #[arg(long)]
        tls_key: std::path::PathBuf,
    },
}

#[cfg(not(windows))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    run().await.map(|_| ())
}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let outcome = runtime.block_on(run());
    if matches!(&outcome, Ok(true)) {
        // The service has closed, but Windows STDIO may still have a blocking
        // stdin read waiting for the client to close its end of the pipe.
        runtime.shutdown_background();
    }
    outcome.map(|_| ())
}

async fn run() -> anyhow::Result<bool> {
    let arguments = Arguments::parse();
    let config = if arguments.no_start_daemon {
        alcomd_client::ClientConfig::for_application().without_daemon_start()
    } else {
        alcomd_client::ClientConfig::for_application()
    };

    match arguments.command.unwrap_or(Command::Stdio) {
        Command::Stdio => {
            let (input, output) = rmcp::transport::stdio_pipes();
            return alcomd_mcp::serve_connected_stdio_until(
                input,
                output,
                config,
                install_shutdown(),
            )
            .await;
        }
        Command::Connect { port, client } => {
            let header = alcomd_mcp::loopback_authorization(port).await?;
            let token = header
                .to_str()?
                .strip_prefix("Bearer ")
                .ok_or_else(|| anyhow::anyhow!("invalid local MCP credential"))?;
            let mut child = tokio::process::Command::new(&client[0])
                .args(&client[1..])
                .env("ALCOMD_MCP_BEARER_TOKEN", token)
                .spawn()?;
            tokio::select! {
                status = child.wait() => anyhow::ensure!(status?.success(), "MCP client exited unsuccessfully"),
                () = install_shutdown() => {}
            }
        }
        Command::Serve { port } => {
            let server = alcomd_mcp::HttpServer::bind(port, config).await?;
            eprintln!("http://{}/mcp", server.local_addr()?);
            server.run_until(shutdown()).await?;
        }
        Command::ServeHttps {
            port,
            tls_cert,
            tls_key,
        } => {
            let server =
                alcomd_mcp::HttpServer::bind_https(port, config, tls_cert, tls_key).await?;
            eprintln!("https://localhost:{port}/mcp");
            server.run_until(shutdown()).await?;
        }
    }
    Ok(false)
}

async fn install_shutdown() {
    #[cfg(windows)]
    alcomd_platform::wait_for_windows_inno_shutdown().await;
    #[cfg(not(windows))]
    std::future::pending::<()>().await;
}

async fn shutdown() {
    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
            return;
        }
    }
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        () = install_shutdown() => {}
    }
}
