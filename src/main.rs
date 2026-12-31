use anyhow::{Context, Result, bail};
use auauah::{
    fleet::Fleet,
    metrics::{self, Asked, Metrics, Period},
    safe::{Pace, Safe},
    settings::Settings,
    triage::{Board, Scope, Triager},
    web,
};
use clap::{Parser, Subcommand};
use std::{path::PathBuf, sync::Arc};

/// One page for all the Amaru Light bots on a machine.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The settings file. Without it: auauah.yaml here, else
    /// ~/.config/auauah/auauah.yaml, if there is one.
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Suggest what to do with the open issues of your projects. It prints a
    /// report in Markdown and changes nothing on GitHub.
    Triage {
        /// Projects as owner/name; without any, those of the settings.
        repos: Vec<String>,
        /// Issues of each project to send to the model at most, the newest
        /// first.
        #[arg(long, default_value_t = 40)]
        limit: usize,
        /// Look only at this issue. Can be given several times.
        #[arg(long = "issue", value_name = "NUMBER")]
        only: Vec<u64>,
    },
    /// Print a report about your own numbers, in Markdown: what got merged,
    /// how much of your attention it took and how long others waited for
    /// you. Without a period, it is about last week.
    Report {
        #[command(flatten)]
        period: Asked,
    },
    /// Print the prompt for the model, to start your own from.
    Prompt,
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
    match cli.command {
        None => serve(settings).await,
        Some(Command::Triage { repos, limit, only }) => {
            triage(settings, &repos, &Scope { limit, only }).await
        }
        Some(Command::Report { period }) => report(settings, &period).await,
        Some(Command::Prompt) => {
            print!("{}", settings.prompt_text()?);
            Ok(())
        }
    }
}

/// Print the report of each project.
async fn triage(settings: Settings, repos: &[String], scope: &Scope) -> Result<()> {
    let projects = if repos.is_empty() {
        settings.projects.clone()
    } else {
        let named = repos.iter().map(|repo| settings.project(repo));
        named.collect::<Result<_>>()?
    };
    if projects.is_empty() {
        bail!("no projects: list them in the settings, or name one: auauah triage owner/name");
    }
    let triager = Triager::new(settings).await?;
    let mut failed = 0;
    for project in &projects {
        match triager.report(project, scope).await {
            Ok(report) => println!("{report}"),
            Err(e) => {
                eprintln!("Cannot look at {e:#}");
                failed += 1;
            }
        }
    }
    if failed > 0 {
        bail!("{failed} of {} projects could not be read", projects.len());
    }
    Ok(())
}

async fn report(settings: Settings, asked: &Asked) -> Result<()> {
    let period = Period::asked(asked)?.unwrap_or_else(Period::last_week);
    eprintln!("Reading GitHub. The first time takes a few minutes.");
    let report = Box::pin(metrics::once(settings, period)).await?;
    let report = report.context("the settings turn GitHub off (github.enabled)")?;
    print!("{}", report.markdown());
    Ok(())
}

async fn serve(settings: Settings) -> Result<()> {
    let listen = settings.listen;
    let fleet = Fleet::new(settings.clone())?;
    let metrics = Metrics::new(settings.clone(), Arc::clone(&fleet))?;
    let safe = Safe::new(&settings, Pace::default())?;
    let board = Board::new(settings, Arc::clone(&fleet))?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("cannot listen on {listen}"))?;
    println!("Auauah: http://{listen}");
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(Arc::clone(&fleet).watch());
    if let Some(board) = &board {
        tasks.spawn(Arc::clone(board).watch());
    }
    if let Some(metrics) = &metrics {
        tasks.spawn(Arc::clone(metrics).watch());
    }
    if let Some(safe) = &safe {
        tasks.spawn(Arc::clone(safe).watch());
    }
    axum::serve(listener, web::router(fleet, board, metrics, safe))
        .with_graceful_shutdown(async {
            // Without the signal handler, the system's default ends the process.
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
