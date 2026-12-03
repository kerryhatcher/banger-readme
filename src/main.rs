mod config;
mod git;
mod install;
mod mcp;
mod plugin;
mod score;

use anyhow::Result;
use clap::{Parser, Subcommand};
use colored::*;

/// rmb — Create and rate great READMEs.
///
/// Scores READMEs (and their associated project files) against research-backed
/// best practices, and bootstraps the rmb skill into your coding agents.
#[derive(Parser)]
#[command(name = "rmb", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Bootstrap the rmb plugin/skill (and Pi extension) into your coding agents (Pi, Claude Code, and Antigravity).
    ///
    /// Fetches the bundled banger-readme plugin and installs it so your agents
    /// can use rmb's README skill, rules, auditor subagent, and MCP server.
    /// Installs to all supported agents by default.
    Install {
        /// Only install for the Pi coding harness.
        #[arg(long, conflicts_with_all = ["claude_only", "antigravity_only"])]
        pi_only: bool,

        /// Only install for Claude Code.
        #[arg(long, conflicts_with_all = ["pi_only", "antigravity_only"])]
        claude_only: bool,

        /// Only install for Google Antigravity (~/.gemini/config/plugins/banger-readme).
        #[arg(long, alias = "agy-only", conflicts_with_all = ["pi_only", "claude_only"])]
        antigravity_only: bool,
    },

    /// Run the banger-readme MCP server over stdio (for Antigravity and other MCP clients).
    Mcp {
        /// Optional workspace root to confine local file and directory scoring.
        #[arg(long)]
        root: Option<std::path::PathBuf>,

        /// Allow fetching remote http(s) README URLs over MCP (disabled by default).
        #[arg(long)]
        allow_remote: bool,
    },

    /// Score a README against best-practice criteria.
    Score {
        /// Path to README.md, URL, or local directory containing a README.
        target: String,

        /// Output machine-readable JSON.
        #[arg(long)]
        json: bool,

        /// Exit with non-zero code if score is below threshold.
        #[arg(long)]
        check: bool,

        /// Minimum acceptable score (default: 70).
        #[arg(long, default_value = "70")]
        threshold: u32,

        /// Skip project hygiene checks (for remote URLs without repo access).
        #[arg(long)]
        no_hygiene: bool,

        /// Enable deep analysis (image similarity comparisons).
        #[arg(long)]
        deep: bool,

        /// Enable link checking (broken link detection).
        #[arg(long)]
        links: bool,

        /// Enable multi-language README scoring.
        #[arg(long)]
        multi_lang: bool,
    },
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp(None)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Install {
            pi_only,
            claude_only,
            antigravity_only,
        } => {
            cmd_install(pi_only, claude_only, antigravity_only)?;
        }
        Commands::Mcp { root, allow_remote } => {
            let config = mcp::McpConfig::resolve(root, allow_remote)?;
            mcp::run_stdio_server(config)?;
        }
        Commands::Score {
            target,
            json,
            check,
            threshold,
            no_hygiene,
            deep,
            links,
            multi_lang,
        } => {
            cmd_score(&ScoreArgs {
                target,
                json,
                check,
                threshold,
                no_hygiene,
                deep,
                links,
                multi_lang,
            })?;
        }
    }

    Ok(())
}

const SELF_INSTALL_REPO: &str = "https://github.com/kerryhatcher/banger-readme";

/// Bootstrap the rmb plugin into Pi, Claude Code, and/or Antigravity by fetching
/// the bundled banger-readme plugin and installing it.
fn cmd_install(pi_only: bool, claude_only: bool, antigravity_only: bool) -> Result<()> {
    println!(
        "{} Fetching banger-readme plugin from GitHub...",
        "→".cyan().bold()
    );

    // Clone the repo to a temp directory
    let temp = git::clone_to_temp(SELF_INSTALL_REPO, None)?;
    let plugin_dir = temp.path().join("plugin");

    if !plugin_dir.exists() {
        anyhow::bail!("Plugin directory not found in cloned repo");
    }

    println!("{} Detecting plugin type...", "→".cyan().bold());

    let plugin = plugin::detect(&plugin_dir)?;

    println!(
        "{} Detected: {} — {}",
        "✓".green().bold(),
        plugin.name().green(),
        plugin.description().dimmed()
    );

    let paths = config::InstallPaths::detect();
    let targets = install::InstallTargets::from_flags(pi_only, claude_only, antigravity_only);

    // Get git metadata
    let repo = git2::Repository::open(temp.path()).ok();
    let commit_sha = repo.as_ref().and_then(|r| git::head_sha(r).ok());

    install::install_from_dir(
        &plugin_dir,
        &plugin,
        &paths,
        targets,
        Some(SELF_INSTALL_REPO),
        commit_sha.as_deref(),
    )?;

    println!("\n{} Done!", "🎉".green().bold());

    Ok(())
}

struct ScoreArgs {
    target: String,
    json: bool,
    check: bool,
    threshold: u32,
    no_hygiene: bool,
    deep: bool,
    links: bool,
    multi_lang: bool,
}

fn cmd_score(args: &ScoreArgs) -> Result<()> {
    use std::path::Path;

    let target = args.target.as_str();

    // Resolve target: URL, file, or directory
    let (raw, repo_dir) = if target.starts_with("http://") || target.starts_with("https://") {
        println!("{} Fetching {}...", "→".cyan().bold(), target.dimmed());
        let (body, _url) = score::engine::fetch_readme(target)?;
        (body, None)
    } else {
        let path = Path::new(target);
        if path.is_dir() {
            match score::engine::find_readme(path) {
                Some(readme_path) => {
                    println!(
                        "{} Found {}...",
                        "→".cyan().bold(),
                        readme_path.display().to_string().dimmed()
                    );
                    let body = std::fs::read_to_string(&readme_path)?;
                    let repo_dir = if args.no_hygiene { None } else { Some(path) };
                    (body, repo_dir)
                }
                None => {
                    anyhow::bail!("No README found in directory: {}", path.display());
                }
            }
        } else if path.is_file() {
            let body = std::fs::read_to_string(path)?;
            let repo_dir = if args.no_hygiene { None } else { path.parent() };
            (body, repo_dir)
        } else {
            anyhow::bail!("Target not found: {target}");
        }
    };

    let report =
        score::engine::score_readme(&raw, repo_dir, args.deep, args.links, args.multi_lang);

    if args.json {
        report.print_json();
    } else {
        report.print_terminal();
    }

    if args.check && (report.score as u32) < args.threshold {
        std::process::exit(1);
    }

    Ok(())
}
