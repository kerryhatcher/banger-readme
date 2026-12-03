use anyhow::{Context, Result};
use colored::*;
use std::fs;
use std::path::Path;

use crate::config::{DetectedAgents, InstallPaths};
use crate::git;
use crate::plugin::PluginType;

/// Explicit CLI target flags for `rmb install`.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstallTargetFlags {
    pub pi_only: bool,
    pub claude_only: bool,
    pub antigravity_only: bool,
    pub codex_only: bool,
    pub all: bool,
}

/// Target coding agents selected for installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallTargets {
    pub pi: bool,
    pub claude: bool,
    pub antigravity: bool,
    pub codex: bool,
}

impl InstallTargets {
    pub fn all() -> Self {
        Self {
            pi: true,
            claude: true,
            antigravity: true,
            codex: true,
        }
    }

    pub fn any(self) -> bool {
        self.pi || self.claude || self.antigravity || self.codex
    }

    pub fn from_detected(detected: DetectedAgents) -> Self {
        Self {
            pi: detected.pi,
            claude: detected.claude,
            antigravity: detected.antigravity,
            codex: detected.codex,
        }
    }

    pub fn resolve(flags: InstallTargetFlags, detected: DetectedAgents) -> Self {
        if flags.all {
            Self::all()
        } else if flags.pi_only {
            Self {
                pi: true,
                claude: false,
                antigravity: false,
                codex: false,
            }
        } else if flags.claude_only {
            Self {
                pi: false,
                claude: true,
                antigravity: false,
                codex: false,
            }
        } else if flags.antigravity_only {
            Self {
                pi: false,
                claude: false,
                antigravity: true,
                codex: false,
            }
        } else if flags.codex_only {
            Self {
                pi: false,
                claude: false,
                antigravity: false,
                codex: true,
            }
        } else {
            Self::from_detected(detected)
        }
    }
}

/// Additional context for installing from a local plugin directory.
pub struct InstallContext<'a> {
    pub targets: InstallTargets,
    pub codex_plugin_dir: Option<&'a Path>,
    pub git_url: Option<&'a str>,
    pub commit_sha: Option<&'a str>,
}

/// Install the bundled rmb plugin from a local directory to selected coding agents.
pub fn install_from_dir(
    dir: &Path,
    plugin: &PluginType,
    paths: &InstallPaths,
    ctx: &InstallContext<'_>,
) -> Result<()> {
    let targets = ctx.targets;

    // Any Pi extension bundled alongside the skill (plugin/extensions/) is
    // installed for every plugin type that targets Pi.
    if targets.pi {
        let extensions_dir = dir.join("extensions");
        if extensions_dir.is_dir() {
            install_pi_extensions(&extensions_dir, paths)?;
        }
    }

    match plugin {
        PluginType::PiSkill(meta) => {
            if targets.pi {
                install_pi_skill(dir, meta, paths)?;
            }
            if targets.codex {
                install_codex_skills(ctx.codex_plugin_dir, dir, &meta.name, paths)?;
            }
        }
        PluginType::ClaudePlugin(meta) => {
            if targets.claude {
                install_claude_plugin(dir, meta, paths, ctx.git_url, ctx.commit_sha)?;
            }
            if targets.codex {
                install_codex_skills(ctx.codex_plugin_dir, dir, &meta.name, paths)?;
            }
        }
        PluginType::Both { pi, claude } => {
            if targets.pi {
                install_pi_skill(dir, pi, paths)?;
            }
            if targets.claude {
                install_claude_plugin(dir, claude, paths, ctx.git_url, ctx.commit_sha)?;
            }
            if targets.antigravity && has_antigravity_manifest(dir) {
                install_antigravity_plugin(dir, &claude.name, paths)?;
            }
            if targets.codex {
                install_codex_skills(ctx.codex_plugin_dir, dir, &claude.name, paths)?;
            }
        }
        PluginType::OpenPlugin(meta) => {
            install_open_plugin(dir, meta, paths, ctx)?;
        }
    }
    Ok(())
}

fn has_antigravity_manifest(dir: &Path) -> bool {
    dir.join("plugin.json").exists()
        || dir.join(".antigravity-plugin").join("plugin.json").exists()
        || dir.join(".gemini-plugin").join("plugin.json").exists()
}

fn validate_plugin_dir_name(name: &str) -> Result<()> {
    use std::path::Component;

    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(seg)), None)
            if !seg.is_empty() && !name.contains('/') && !name.contains('\\') =>
        {
            Ok(())
        }
        _ => anyhow::bail!(
            "Invalid plugin name '{name}': must be a single path segment without separators or traversal"
        ),
    }
}

/// Stage a full copy of `src` inside `parent_dir` and swap it into `<parent_dir>/<name>/`
/// with rollback of any existing installation if activation fails.
fn install_dir_staged(src: &Path, parent_dir: &Path, name: &str, label: &str) -> Result<()> {
    validate_plugin_dir_name(name)?;
    fs::create_dir_all(parent_dir).context(format!(
        "Failed to create {label} parent directory: {}",
        parent_dir.display()
    ))?;

    let dest = parent_dir.join(name);
    println!(
        "{} Installing {label} '{}' to {}",
        "→".cyan().bold(),
        name.green(),
        dest.display().to_string().dimmed()
    );

    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}.staging-"))
        .tempdir_in(parent_dir)
        .context(format!("Failed to create staging directory for {label}"))?;
    let staged_copy = staging.path().join(name);
    copy_dir_recursive(src, &staged_copy).context(format!(
        "Failed to stage {label} copy at {}",
        staged_copy.display()
    ))?;

    let backup = if dest.exists() {
        println!(
            "  {} Existing installation found, replacing...",
            "⚠".yellow()
        );
        let backup_path = staging.path().join(format!("{name}.backup"));
        fs::rename(&dest, &backup_path).context(format!(
            "Failed to move existing {label} aside at {}",
            dest.display()
        ))?;
        Some(backup_path)
    } else {
        None
    };

    if let Err(err) = fs::rename(&staged_copy, &dest) {
        if let Some(backup_path) = backup {
            let _ = fs::rename(&backup_path, &dest);
        }
        return Err(err).context(format!(
            "Failed to activate staged {label} at {}",
            dest.display()
        ));
    }

    println!(
        "  {} {label} '{}' installed successfully",
        "✓".green().bold(),
        name.green()
    );

    Ok(())
}

/// Install an Antigravity plugin into `~/.gemini/config/plugins/<name>/`.
pub(crate) fn install_antigravity_plugin(
    dir: &Path,
    name: &str,
    paths: &InstallPaths,
) -> Result<()> {
    install_dir_staged(dir, &paths.antigravity_plugins, name, "Antigravity plugin")
}

/// Install Codex user-level skills into `~/.agents/skills/<skill>/`.
/// Prefers `codex-plugin/skills/` when bundled in the repository and falls back
/// to `plugin/skills/` or a root `SKILL.md`.
pub(crate) fn install_codex_skills(
    codex_plugin_dir: Option<&Path>,
    fallback_plugin_dir: &Path,
    fallback_name: &str,
    paths: &InstallPaths,
) -> Result<()> {
    let preferred_skills = codex_plugin_dir
        .map(|d| d.join("skills"))
        .filter(|d| d.is_dir());
    let fallback_skills = fallback_plugin_dir.join("skills");

    let skills_root =
        preferred_skills.or_else(|| fallback_skills.is_dir().then_some(fallback_skills));

    if let Some(root) = skills_root {
        let mut installed = 0usize;
        for entry in fs::read_dir(&root).context(format!(
            "Failed to read Codex skills directory: {}",
            root.display()
        ))? {
            let entry = entry?;
            let skill_src = entry.path();
            if !skill_src.is_dir() || !skill_src.join("SKILL.md").is_file() {
                continue;
            }
            let skill_name = entry.file_name().to_string_lossy().to_string();
            install_dir_staged(&skill_src, &paths.codex_skills, &skill_name, "Codex skill")?;
            installed += 1;
        }
        if installed > 0 {
            return Ok(());
        }
    }

    if fallback_plugin_dir.join("SKILL.md").is_file() {
        install_dir_staged(
            fallback_plugin_dir,
            &paths.codex_skills,
            fallback_name,
            "Codex skill",
        )?;
        return Ok(());
    }

    anyhow::bail!(
        "No Codex skill (SKILL.md) found in {}",
        fallback_plugin_dir.display()
    );
}

/// Install Pi extensions (TypeScript/JavaScript files) into
/// ~/.pi/agent/extensions/ so Pi auto-discovers them on the next start.
fn install_pi_extensions(dir: &Path, paths: &InstallPaths) -> Result<()> {
    const EXTENSIONS: [&str; 3] = ["ts", "js", "mjs"];

    fs::create_dir_all(&paths.pi_extensions).context("Failed to create Pi extensions directory")?;

    for entry in fs::read_dir(dir).context("Failed to read extensions directory")? {
        let entry = entry?;
        let source = entry.path();
        if !source.is_file() {
            continue;
        }

        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if !EXTENSIONS.contains(&extension) {
            continue;
        }

        let file_name = source
            .file_name()
            .context("Extension file is missing a name")?;
        let dest = paths.pi_extensions.join(file_name);

        println!(
            "{} Installing Pi extension '{}' to {}",
            "→".cyan().bold(),
            file_name.to_string_lossy().green(),
            dest.display().to_string().dimmed()
        );

        fs::copy(&source, &dest)
            .context(format!("Failed to copy extension to {}", dest.display()))?;

        println!(
            "  {} Pi extension '{}' installed successfully",
            "✓".green().bold(),
            file_name.to_string_lossy().green()
        );
    }

    Ok(())
}

/// Install a Pi skill by staging and swapping into ~/.pi/agent/skills/<name>/
fn install_pi_skill(
    dir: &Path,
    meta: &crate::plugin::PiSkillMeta,
    paths: &InstallPaths,
) -> Result<()> {
    install_dir_staged(dir, &paths.pi_skills, &meta.name, "Pi skill")
}

/// Install a Claude Code plugin by copying to the cache and registering it.
fn install_claude_plugin(
    dir: &Path,
    meta: &crate::plugin::ClaudePluginMeta,
    paths: &InstallPaths,
    git_url: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<()> {
    let source_name = git_url
        .and_then(git::repo_slug_from_url)
        .map(|slug| {
            let (owner, _repo) = slug.split_once('/').unwrap_or(("unknown", &slug));
            owner.to_string()
        })
        .unwrap_or_else(|| "local".to_string());

    let version = meta.version.as_deref().unwrap_or("unknown");
    let dest = paths
        .claude_plugins_cache
        .join(&source_name)
        .join(&meta.name)
        .join(version);

    println!(
        "{} Installing Claude Code plugin '{}' to {}",
        "→".cyan().bold(),
        meta.name.green(),
        dest.display().to_string().dimmed()
    );

    if dest.exists() {
        println!(
            "  {} Existing installation found, replacing...",
            "⚠".yellow()
        );
        fs::remove_dir_all(&dest).context(format!(
            "Failed to remove existing plugin at {}",
            dest.display()
        ))?;
    }

    fs::create_dir_all(&dest).context(format!(
        "Failed to create plugin directory: {}",
        dest.display()
    ))?;

    // Copy plugin files
    copy_dir_recursive(dir, &dest)
        .context(format!("Failed to copy plugin to {}", dest.display()))?;

    // Register in installed_plugins.json
    register_claude_plugin(paths, &source_name, meta, &dest, commit_sha)?;

    // If the plugin has a skills/ subdirectory, symlink into ~/.claude/skills/
    let skills_src = dest.join("skills");
    if skills_src.exists() && skills_src.is_dir() {
        install_claude_skills(&skills_src, paths)?;
    }

    println!(
        "  {} Claude Code plugin '{}' installed successfully",
        "✓".green().bold(),
        meta.name.green()
    );

    Ok(())
}

/// Symlink skills from a Claude Code plugin into ~/.claude/skills/
fn install_claude_skills(skills_dir: &Path, paths: &InstallPaths) -> Result<()> {
    fs::create_dir_all(&paths.claude_skills).context("Failed to create Claude skills directory")?;

    for entry in fs::read_dir(skills_dir).context(format!(
        "Failed to read skills directory: {}",
        skills_dir.display()
    ))? {
        let entry = entry?;
        let skill_name = entry.file_name();
        let dest = paths.claude_skills.join(&skill_name);

        if dest.exists() {
            if dest.is_symlink() {
                fs::remove_file(&dest).ok();
            } else {
                println!(
                    "  {} Skipping skill '{}' — destination already exists and is not a symlink",
                    "⚠".yellow(),
                    skill_name.to_string_lossy()
                );
                continue;
            }
        }

        std::os::unix::fs::symlink(entry.path(), &dest).context(format!(
            "Failed to symlink skill '{}'",
            skill_name.to_string_lossy()
        ))?;

        println!(
            "  {} Linked skill '{}'",
            "✓".green(),
            skill_name.to_string_lossy().dimmed()
        );
    }

    Ok(())
}

/// Register a Claude Code plugin in installed_plugins.json.
fn register_claude_plugin(
    paths: &InstallPaths,
    source_name: &str,
    meta: &crate::plugin::ClaudePluginMeta,
    install_path: &Path,
    commit_sha: Option<&str>,
) -> Result<()> {
    use serde_json::{json, Value};

    let plugin_key = format!("{meta_name}@{source_name}", meta_name = meta.name);

    let mut registry: Value = if paths.claude_installed_json.exists() {
        let content = fs::read_to_string(&paths.claude_installed_json)
            .context("Failed to read installed_plugins.json")?;
        serde_json::from_str(&content).unwrap_or_else(|_| {
            json!({
                "version": 2,
                "plugins": {}
            })
        })
    } else {
        json!({
            "version": 2,
            "plugins": {}
        })
    };

    let now = chrono_now();

    let entry = json!([{
        "scope": "user",
        "installPath": install_path.to_string_lossy(),
        "version": meta.version.as_deref().unwrap_or("unknown"),
        "installedAt": now,
        "lastUpdated": now,
        "gitCommitSha": commit_sha.unwrap_or("unknown")
    }]);

    registry["plugins"][&plugin_key] = entry;

    let content =
        serde_json::to_string_pretty(&registry).context("Failed to serialize plugin registry")?;
    fs::write(&paths.claude_installed_json, content)
        .context("Failed to write installed_plugins.json")?;

    Ok(())
}

/// Get current timestamp in ISO 8601 format.
fn chrono_now() -> String {
    use std::time::SystemTime;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    // Simple ISO 8601 without pulling in chrono crate
    let secs = now.as_secs();
    // Convert to a reasonable ISO format
    let days = secs / 86400;
    let time_secs = secs % 86400;
    let hours = time_secs / 3600;
    let minutes = (time_secs % 3600) / 60;
    let seconds = time_secs % 60;

    // Calculate year/month/day from days since epoch (approximate, good enough for metadata)
    let mut y = 1970i64;
    let mut remaining = days as i64;
    loop {
        let days_in_year = if is_leap(y) { 366 } else { 365 };
        if remaining < days_in_year {
            break;
        }
        remaining -= days_in_year;
        y += 1;
    }
    let month_days = if is_leap(y) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    let mut m = 0;
    for (i, &md) in month_days.iter().enumerate() {
        if remaining < md as i64 {
            m = i + 1;
            break;
        }
        remaining -= md as i64;
    }
    let d = remaining + 1;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        y, m, d, hours, minutes, seconds
    )
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

/// Install an Open Plugin to the selected targets (Pi, Claude Code, Antigravity, and/or Codex).
fn install_open_plugin(
    dir: &Path,
    meta: &crate::plugin::OpenPluginMeta,
    paths: &InstallPaths,
    ctx: &InstallContext<'_>,
) -> Result<()> {
    let targets = ctx.targets;
    println!(
        "{} Installing Open Plugin '{}' (v{})...",
        "→".cyan().bold(),
        meta.name.green(),
        meta.version.as_deref().unwrap_or("unknown")
    );

    // Install each skill to Pi
    if targets.pi {
        if let Some(ref skills_dir) = meta.skills_dir {
            for skill_meta in &meta.skills {
                let skill_src = skills_dir.join(&skill_meta.name);
                if skill_src.exists() {
                    install_pi_skill(&skill_src, skill_meta, paths)?;
                }
            }
        } else if !meta.skills.is_empty() {
            // Root SKILL.md — install the whole directory as a single skill
            install_pi_skill(dir, &meta.skills[0], paths)?;
        }
    }

    // Install as Claude Code plugin
    if targets.claude {
        let claude_meta = crate::plugin::ClaudePluginMeta {
            name: meta.name.clone(),
            version: meta.version.clone(),
            description: meta.description.clone(),
            components: vec!["skills".to_string()],
        };
        install_claude_plugin(dir, &claude_meta, paths, ctx.git_url, ctx.commit_sha)?;
    }

    // Install as native Antigravity plugin
    if targets.antigravity {
        if has_antigravity_manifest(dir) {
            install_antigravity_plugin(dir, &meta.name, paths)?;
        } else if !targets.pi && !targets.claude && !targets.codex {
            anyhow::bail!(
                "Antigravity plugin manifest not found in {} (expected plugin.json or .antigravity-plugin/plugin.json)",
                dir.display()
            );
        } else {
            println!(
                "  {} Skipping Antigravity plugin (no Antigravity manifest found)",
                "⚠".yellow()
            );
        }
    }

    // Install Codex user-level skill
    if targets.codex {
        install_codex_skills(ctx.codex_plugin_dir, dir, &meta.name, paths)?;
    }

    println!(
        "  {} Open Plugin '{}' installed successfully",
        "✓".green().bold(),
        meta.name.green()
    );

    Ok(())
}

/// Recursively copy a directory.
fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());

        if file_type.is_dir() {
            // Skip .git directories
            if entry.file_name() == ".git" {
                continue;
            }
            copy_dir_recursive(&src_path, &dest_path)?;
        } else if file_type.is_symlink() {
            let target = fs::read_link(&src_path)?;
            std::os::unix::fs::symlink(&target, &dest_path)?;
        } else {
            fs::copy(&src_path, &dest_path)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{OpenPluginMeta, PiSkillMeta};
    use tempfile::tempdir;

    fn test_paths(root: &Path) -> InstallPaths {
        InstallPaths::from_home(root, None)
    }

    fn test_ctx(targets: InstallTargets, codex_plugin_dir: Option<&Path>) -> InstallContext<'_> {
        InstallContext {
            targets,
            codex_plugin_dir,
            git_url: None,
            commit_sha: None,
        }
    }

    #[test]
    fn install_targets_resolve_uses_detection_and_flag_overrides() {
        let detected = DetectedAgents {
            pi: false,
            claude: true,
            antigravity: true,
            codex: false,
        };

        assert_eq!(
            InstallTargets::resolve(InstallTargetFlags::default(), detected),
            InstallTargets {
                pi: false,
                claude: true,
                antigravity: true,
                codex: false,
            }
        );
        assert_eq!(
            InstallTargets::resolve(
                InstallTargetFlags {
                    all: true,
                    ..Default::default()
                },
                detected
            ),
            InstallTargets::all()
        );
        assert_eq!(
            InstallTargets::resolve(
                InstallTargetFlags {
                    pi_only: true,
                    ..Default::default()
                },
                detected
            ),
            InstallTargets {
                pi: true,
                claude: false,
                antigravity: false,
                codex: false,
            }
        );
        assert_eq!(
            InstallTargets::resolve(
                InstallTargetFlags {
                    claude_only: true,
                    ..Default::default()
                },
                detected
            ),
            InstallTargets {
                pi: false,
                claude: true,
                antigravity: false,
                codex: false,
            }
        );
        assert_eq!(
            InstallTargets::resolve(
                InstallTargetFlags {
                    antigravity_only: true,
                    ..Default::default()
                },
                detected
            ),
            InstallTargets {
                pi: false,
                claude: false,
                antigravity: true,
                codex: false,
            }
        );
        assert_eq!(
            InstallTargets::resolve(
                InstallTargetFlags {
                    codex_only: true,
                    ..Default::default()
                },
                detected
            ),
            InstallTargets {
                pi: false,
                claude: false,
                antigravity: false,
                codex: true,
            }
        );
        assert!(InstallTargets::all().any());
        assert!(!InstallTargets {
            pi: false,
            claude: false,
            antigravity: false,
            codex: false,
        }
        .any());
    }

    #[test]
    fn antigravity_only_installs_only_antigravity_plugin() {
        let src = tempdir().unwrap();
        let home = tempdir().unwrap();

        fs::create_dir_all(src.path().join(".antigravity-plugin")).unwrap();
        fs::write(
            src.path().join(".antigravity-plugin").join("plugin.json"),
            r#"{"name":"banger-readme"}"#,
        )
        .unwrap();
        fs::create_dir_all(src.path().join("skills").join("banger-readme")).unwrap();
        fs::write(
            src.path()
                .join("skills")
                .join("banger-readme")
                .join("SKILL.md"),
            "---\nname: banger-readme\ndescription: test\n---\nBody\n",
        )
        .unwrap();

        let paths = test_paths(home.path());

        let plugin = PluginType::OpenPlugin(OpenPluginMeta {
            name: "banger-readme".to_string(),
            version: Some("0.8.0".to_string()),
            description: Some("test".to_string()),
            author: None,
            license: None,
            skills: vec![PiSkillMeta {
                name: "banger-readme".to_string(),
                description: "test".to_string(),
            }],
            skills_dir: Some(src.path().join("skills")),
        });

        let targets = InstallTargets {
            pi: false,
            claude: false,
            antigravity: true,
            codex: false,
        };
        install_from_dir(src.path(), &plugin, &paths, &test_ctx(targets, None)).unwrap();

        assert!(paths
            .antigravity_plugins
            .join("banger-readme")
            .join(".antigravity-plugin")
            .join("plugin.json")
            .exists());
        assert!(!paths.pi_skills.exists());
        assert!(!paths.claude_plugins_cache.exists());
        assert!(!paths.codex_skills.exists());

        // Re-installing replaces existing installation cleanly via staging swap
        fs::write(
            src.path().join(".antigravity-plugin").join("plugin.json"),
            r#"{"name":"banger-readme","version":"0.8.1"}"#,
        )
        .unwrap();
        install_from_dir(src.path(), &plugin, &paths, &test_ctx(targets, None)).unwrap();
        let updated = fs::read_to_string(
            paths
                .antigravity_plugins
                .join("banger-readme")
                .join(".antigravity-plugin")
                .join("plugin.json"),
        )
        .unwrap();
        assert!(updated.contains("0.8.1"));
    }

    #[test]
    fn codex_only_prefers_codex_plugin_skill_and_falls_back() {
        let repo = tempdir().unwrap();
        let home = tempdir().unwrap();
        let paths = test_paths(home.path());

        let plugin_dir = repo.path().join("plugin");
        fs::create_dir_all(plugin_dir.join("skills/banger-readme")).unwrap();
        fs::write(
            plugin_dir.join("skills/banger-readme/SKILL.md"),
            "fallback skill",
        )
        .unwrap();

        let codex_dir = repo.path().join("codex-plugin");
        fs::create_dir_all(codex_dir.join("skills/banger-readme")).unwrap();
        fs::write(
            codex_dir.join("skills/banger-readme/SKILL.md"),
            "codex tailored skill",
        )
        .unwrap();

        let plugin = PluginType::OpenPlugin(OpenPluginMeta {
            name: "banger-readme".to_string(),
            version: Some("0.8.0".to_string()),
            description: Some("test".to_string()),
            author: None,
            license: None,
            skills: vec![],
            skills_dir: Some(plugin_dir.join("skills")),
        });
        let targets = InstallTargets {
            pi: false,
            claude: false,
            antigravity: false,
            codex: true,
        };

        install_from_dir(
            &plugin_dir,
            &plugin,
            &paths,
            &test_ctx(targets, Some(&codex_dir)),
        )
        .unwrap();
        let installed =
            fs::read_to_string(paths.codex_skills.join("banger-readme/SKILL.md")).unwrap();
        assert_eq!(installed, "codex tailored skill");
        assert!(!paths.antigravity_plugins.exists());

        // Fallback when codex-plugin is absent
        install_from_dir(&plugin_dir, &plugin, &paths, &test_ctx(targets, None)).unwrap();
        let fallback =
            fs::read_to_string(paths.codex_skills.join("banger-readme/SKILL.md")).unwrap();
        assert_eq!(fallback, "fallback skill");
    }

    #[test]
    fn antigravity_install_rejects_traversal_name() {
        let src = tempdir().unwrap();
        let home = tempdir().unwrap();
        let paths = test_paths(home.path());

        assert!(install_antigravity_plugin(src.path(), "../escape", &paths).is_err());
        assert!(install_antigravity_plugin(src.path(), "a/b", &paths).is_err());
        assert!(install_antigravity_plugin(src.path(), "", &paths).is_err());
    }

    #[test]
    fn installs_pi_extension_files_and_skips_others() {
        let root = tempdir().unwrap();
        let src = root.path().join("plugin/extensions");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("banger-readme.ts"), "export default () => {};").unwrap();
        fs::write(src.join("notes.txt"), "ignore me").unwrap();

        let paths = test_paths(root.path());
        install_pi_extensions(&src, &paths).unwrap();

        assert!(paths.pi_extensions.join("banger-readme.ts").exists());
        assert!(!paths.pi_extensions.join("notes.txt").exists());
    }

    #[test]
    fn install_from_dir_respects_pi_gate() {
        let root = tempdir().unwrap();
        let plugin = root.path().join("plugin");
        fs::create_dir_all(plugin.join("extensions")).unwrap();
        fs::write(
            plugin.join("extensions/banger-readme.ts"),
            "export default () => {};",
        )
        .unwrap();

        let paths = test_paths(root.path());
        let meta = PiSkillMeta {
            name: "banger-readme".to_string(),
            description: "test".to_string(),
        };
        let targets = InstallTargets {
            pi: false,
            claude: false,
            antigravity: false,
            codex: false,
        };

        install_from_dir(
            &plugin,
            &PluginType::PiSkill(meta),
            &paths,
            &test_ctx(targets, None),
        )
        .unwrap();
        assert!(!paths.pi_extensions.exists());
    }

    #[test]
    fn install_from_dir_installs_bundled_extension() {
        let root = tempdir().unwrap();
        let plugin = root.path().join("plugin");
        fs::create_dir_all(plugin.join("extensions")).unwrap();
        fs::write(plugin.join("SKILL.md"), "# skill").unwrap();
        fs::write(
            plugin.join("extensions/banger-readme.ts"),
            "export default () => {};",
        )
        .unwrap();

        let paths = test_paths(root.path());
        let meta = PiSkillMeta {
            name: "banger-readme".to_string(),
            description: "test".to_string(),
        };
        let targets = InstallTargets {
            pi: true,
            claude: false,
            antigravity: false,
            codex: false,
        };

        install_from_dir(
            &plugin,
            &PluginType::PiSkill(meta),
            &paths,
            &test_ctx(targets, None),
        )
        .unwrap();

        assert!(paths.pi_extensions.join("banger-readme.ts").exists());
        assert!(paths.pi_skills.join("banger-readme/SKILL.md").exists());
    }

    #[test]
    fn install_pi_skill_replaces_existing_directory() {
        let root = tempdir().unwrap();
        let skill_dir = root.path().join("plugin/skills/banger-readme");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(skill_dir.join("SKILL.md"), "# skill").unwrap();

        let paths = test_paths(root.path());
        fs::create_dir_all(paths.pi_skills.join("banger-readme")).unwrap();
        fs::write(paths.pi_skills.join("banger-readme/stale.md"), "old").unwrap();

        let meta = PiSkillMeta {
            name: "banger-readme".to_string(),
            description: "test".to_string(),
        };
        install_pi_skill(&skill_dir, &meta, &paths).unwrap();

        let installed = paths.pi_skills.join("banger-readme");
        assert!(installed.join("SKILL.md").exists());
        assert!(!installed.join("stale.md").exists());
    }

    #[test]
    fn codex_install_supports_root_skill_and_errors_when_missing() {
        let root = tempdir().unwrap();
        let home = tempdir().unwrap();
        let paths = test_paths(home.path());

        let single_skill = root.path().join("single");
        fs::create_dir_all(&single_skill).unwrap();
        fs::write(single_skill.join("SKILL.md"), "root skill").unwrap();

        install_codex_skills(None, &single_skill, "banger-readme", &paths).unwrap();
        assert_eq!(
            fs::read_to_string(paths.codex_skills.join("banger-readme/SKILL.md")).unwrap(),
            "root skill"
        );

        let empty = root.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(install_codex_skills(None, &empty, "banger-readme", &paths).is_err());
    }

    #[test]
    fn open_plugin_antigravity_missing_manifest_behavior() {
        let src = tempdir().unwrap();
        let home = tempdir().unwrap();
        let paths = test_paths(home.path());
        fs::create_dir_all(src.path().join("skills/banger-readme")).unwrap();
        fs::write(src.path().join("skills/banger-readme/SKILL.md"), "skill").unwrap();

        let plugin = PluginType::OpenPlugin(OpenPluginMeta {
            name: "banger-readme".to_string(),
            version: Some("0.8.0".to_string()),
            description: None,
            author: None,
            license: None,
            skills: vec![],
            skills_dir: Some(src.path().join("skills")),
        });

        let agy_only = InstallTargets {
            pi: false,
            claude: false,
            antigravity: true,
            codex: false,
        };
        assert!(install_from_dir(src.path(), &plugin, &paths, &test_ctx(agy_only, None)).is_err());

        let agy_and_codex = InstallTargets {
            pi: false,
            claude: false,
            antigravity: true,
            codex: true,
        };
        install_from_dir(src.path(), &plugin, &paths, &test_ctx(agy_and_codex, None)).unwrap();
        assert!(paths.codex_skills.join("banger-readme/SKILL.md").exists());
        assert!(!paths.antigravity_plugins.exists());
    }
}
