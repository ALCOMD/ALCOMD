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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    let config = if arguments.no_start_daemon {
        alcomd_client::ClientConfig::default().without_daemon_start()
    } else {
        alcomd_client::ClientConfig::default()
    };

    match arguments.command.unwrap_or(Command::Stdio) {
        Command::Stdio => {
            let (input, output) = rmcp::transport::stdio_pipes();
            alcomd_mcp::serve_connected_stdio(input, output, config).await?;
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
    Ok(())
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
    let _ = tokio::signal::ctrl_c().await;
}
