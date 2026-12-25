use anyhow::{Context, Result};
use auauah::{fleet::Fleet, settings::Settings, web};
use clap::Parser;
use std::{path::PathBuf, sync::Arc};

/// One page for all the Amaru Light bots on a machine.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The settings file. Without it: auauah.yaml here, else
    /// ~/.config/auauah/auauah.yaml, if there is one.
    #[arg(short, long)]
    config: Option<PathBuf>,
}

/// The settings file to read when none is named.
fn default_config() -> PathBuf {
    let here = PathBuf::from("auauah.yaml");
    match std::env::home_dir() {
        Some(home) if !here.exists() => home.join(".config/auauah/auauah.yaml"),
        _ => here,
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let settings = match &cli.config {
        Some(path) => Settings::load(path, true)?,
        None => Settings::load(&default_config(), false)?,
    };
    let listen = settings.listen;
    let fleet = Fleet::new(settings)?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("cannot listen on {listen}"))?;
    println!("Auauah: http://{listen}");
    let watch = tokio::spawn(Arc::clone(&fleet).watch());
    axum::serve(listener, web::router(fleet))
        .with_graceful_shutdown(async {
            // Without the signal handler, the system's default ends the process.
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    watch.abort();
    Ok(())
}
