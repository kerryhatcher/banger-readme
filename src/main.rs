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
    /// Bootstrap the rmb plugin/skill into your installed coding agents (Pi, Claude Code, Antigravity, and Codex).
    ///
    /// By default, auto-detects which supported coding agents are installed on
    /// this machine and installs only to those. Use `--all` or a `--*-only`
    /// flag to override target selection.
    Install {
        /// Only install for the Pi coding harness.
        #[arg(long, conflicts_with_all = ["claude_only", "antigravity_only", "codex_only", "all"])]
        pi_only: bool,

        /// Only install for Claude Code.
        #[arg(long, conflicts_with_all = ["pi_only", "antigravity_only", "codex_only", "all"])]
        claude_only: bool,

        /// Only install for Google Antigravity (~/.gemini/config/plugins/banger-readme).
        #[arg(long, alias = "agy-only", conflicts_with_all = ["pi_only", "claude_only", "codex_only", "all"])]
        antigravity_only: bool,

        /// Only install for OpenAI Codex (~/.agents/skills/banger-readme).
        #[arg(long, conflicts_with_all = ["pi_only", "claude_only", "antigravity_only", "all"])]
        codex_only: bool,

        /// Install to all supported coding agents (Pi, Claude Code, Antigravity, Codex) regardless of auto-detection.
        #[arg(long, conflicts_with_all = ["pi_only", "claude_only", "antigravity_only", "codex_only"])]
        all: bool,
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
            codex_only,
            all,
        } => {
            cmd_install(install::InstallTargetFlags {
                pi_only,
                claude_only,
                antigravity_only,
                codex_only,
                all,
            })?;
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

/// Bootstrap the rmb plugin into detected or explicitly selected coding agents
/// (Pi, Claude Code, Antigravity, and Codex).
fn cmd_install(flags: install::InstallTargetFlags) -> Result<()> {
    let paths = config::InstallPaths::detect();
    let detected = paths.detect_installed();
    let targets = install::InstallTargets::resolve(flags, detected);

    if !targets.any() {
        println!(
            "{} No supported coding agents detected (checked Pi, Claude Code, Antigravity, Codex).",
            "⚠".yellow()
        );
        println!(
            "  Pass --all to install for every agent, or pick one with --pi-only, --claude-only, --antigravity-only, or --codex-only."
        );
        return Ok(());
    }

    let explicit = flags.all
        || flags.pi_only
        || flags.claude_only
        || flags.antigravity_only
        || flags.codex_only;
    if !explicit {
        println!(
            "{} Detected installed agents: {}",
            "✓".green().bold(),
            detected.names().join(", ").green()
        );
    }

    println!(
        "{} Fetching banger-readme plugin from GitHub...",
        "→".cyan().bold()
    );

    // Clone the repo to a temp directory
    let temp = git::clone_to_temp(SELF_INSTALL_REPO, None)?;
    let plugin_dir = temp.path().join("plugin");
    let codex_plugin_dir = temp.path().join("codex-plugin");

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

    // Get git metadata
    let repo = git2::Repository::open(temp.path()).ok();
    let commit_sha = repo.as_ref().and_then(|r| git::head_sha(r).ok());

    let ctx = install::InstallContext {
        targets,
        codex_plugin_dir: codex_plugin_dir
            .is_dir()
            .then_some(codex_plugin_dir.as_path()),
        git_url: Some(SELF_INSTALL_REPO),
        commit_sha: commit_sha.as_deref(),
    };

    install::install_from_dir(&plugin_dir, &plugin, &paths, &ctx)?;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_install_target_flags() {
        let default_cli = Cli::try_parse_from(["rmb", "install"]).unwrap();
        assert!(matches!(
            default_cli.command,
            Commands::Install {
                pi_only: false,
                claude_only: false,
                antigravity_only: false,
                codex_only: false,
                all: false,
            }
        ));

        let codex_cli = Cli::try_parse_from(["rmb", "install", "--codex-only"]).unwrap();
        assert!(matches!(
            codex_cli.command,
            Commands::Install {
                codex_only: true,
                ..
            }
        ));

        let all_cli = Cli::try_parse_from(["rmb", "install", "--all"]).unwrap();
        assert!(matches!(
            all_cli.command,
            Commands::Install { all: true, .. }
        ));

        assert!(Cli::try_parse_from(["rmb", "install", "--all", "--codex-only"]).is_err());
    }
}
