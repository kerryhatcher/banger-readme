use anyhow::{Context, Result};
use colored::*;
use std::fs;
use std::path::Path;

use crate::config::InstallPaths;
use crate::git;
use crate::plugin::PluginType;

/// Target coding agents selected for installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallTargets {
    pub pi: bool,
    pub claude: bool,
    pub antigravity: bool,
}

impl InstallTargets {
    pub fn from_flags(pi_only: bool, claude_only: bool, antigravity_only: bool) -> Self {
        if pi_only {
            Self {
                pi: true,
                claude: false,
                antigravity: false,
            }
        } else if claude_only {
            Self {
                pi: false,
                claude: true,
                antigravity: false,
            }
        } else if antigravity_only {
            Self {
                pi: false,
                claude: false,
                antigravity: true,
            }
        } else {
            Self {
                pi: true,
                claude: true,
                antigravity: true,
            }
        }
    }
}

/// Install the bundled rmb plugin from a local directory to Pi, Claude Code, and/or Antigravity.
pub fn install_from_dir(
    dir: &Path,
    plugin: &PluginType,
    paths: &InstallPaths,
    targets: InstallTargets,
    git_url: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<()> {
    // Any Pi extension bundled alongside the skill (plugin/extensions/) is
    // installed for every plugin type that targets Pi.
    if targets.pi {
        let extensions_dir = dir.join("extensions");
        if extensions_dir.is_dir() {
            install_pi_extensions(&extensions_dir, paths)?;
        }
    } else {
        println!("{} Skipping Pi resources (not selected)", "⚠".yellow());
    }

    match plugin {
        PluginType::PiSkill(meta) => {
            if targets.pi {
                install_pi_skill(dir, meta, paths)?;
            } else {
                println!("{} Skipping Pi skill (not selected)", "⚠".yellow());
            }
        }
        PluginType::ClaudePlugin(meta) => {
            if targets.claude {
                install_claude_plugin(dir, meta, paths, git_url, commit_sha)?;
            } else {
                println!(
                    "{} Skipping Claude Code plugin (not selected)",
                    "⚠".yellow()
                );
            }
        }
        PluginType::Both { pi, claude } => {
            if targets.pi {
                install_pi_skill(dir, pi, paths)?;
            }
            if targets.claude {
                install_claude_plugin(dir, claude, paths, git_url, commit_sha)?;
            }
            if targets.antigravity && has_antigravity_manifest(dir) {
                install_antigravity_plugin(dir, &claude.name, paths)?;
            }
        }
        PluginType::OpenPlugin(meta) => {
            install_open_plugin(dir, meta, paths, targets, git_url, commit_sha)?;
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

/// Install an Antigravity plugin by staging a full copy inside
/// `~/.gemini/config/plugins/` and swapping it into `<name>/` with rollback on failure.
pub(crate) fn install_antigravity_plugin(
    dir: &Path,
    name: &str,
    paths: &InstallPaths,
) -> Result<()> {
    validate_plugin_dir_name(name)?;
    fs::create_dir_all(&paths.antigravity_plugins).context(format!(
        "Failed to create Antigravity plugins directory: {}",
        paths.antigravity_plugins.display()
    ))?;

    let dest = paths.antigravity_plugins.join(name);
    println!(
        "{} Installing Antigravity plugin '{}' to {}",
        "→".cyan().bold(),
        name.green(),
        dest.display().to_string().dimmed()
    );

    let staging = tempfile::Builder::new()
        .prefix(&format!(".{name}.staging-"))
        .tempdir_in(&paths.antigravity_plugins)
        .context("Failed to create staging directory for Antigravity plugin")?;
    let staged_plugin = staging.path().join(name);
    copy_dir_recursive(dir, &staged_plugin).context(format!(
        "Failed to stage Antigravity plugin copy at {}",
        staged_plugin.display()
    ))?;

    let backup = if dest.exists() {
        println!(
            "  {} Existing installation found, replacing...",
            "⚠".yellow()
        );
        let backup_path = staging.path().join(format!("{name}.backup"));
        fs::rename(&dest, &backup_path).context(format!(
            "Failed to move existing Antigravity plugin aside at {}",
            dest.display()
        ))?;
        Some(backup_path)
    } else {
        None
    };

    if let Err(err) = fs::rename(&staged_plugin, &dest) {
        if let Some(backup_path) = backup {
            let _ = fs::rename(&backup_path, &dest);
        }
        return Err(err).context(format!(
            "Failed to activate staged Antigravity plugin at {}",
            dest.display()
        ));
    }

    println!(
        "  {} Antigravity plugin '{}' installed successfully",
        "✓".green().bold(),
        name.green()
    );

    Ok(())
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

/// Install a Pi skill by copying the directory to ~/.pi/agent/skills/<name>/
fn install_pi_skill(
    dir: &Path,
    meta: &crate::plugin::PiSkillMeta,
    paths: &InstallPaths,
) -> Result<()> {
    let dest = paths.pi_skills.join(&meta.name);

    println!(
        "{} Installing Pi skill '{}' to {}",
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
            "Failed to remove existing skill at {}",
            dest.display()
        ))?;
    }

    copy_dir_recursive(dir, &dest)
        .context(format!("Failed to copy skill to {}", dest.display()))?;

    println!(
        "  {} Pi skill '{}' installed successfully",
        "✓".green().bold(),
        meta.name.green()
    );

    Ok(())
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

/// Install an Open Plugin to the selected targets (Pi, Claude Code, and/or Antigravity).
fn install_open_plugin(
    dir: &Path,
    meta: &crate::plugin::OpenPluginMeta,
    paths: &InstallPaths,
    targets: InstallTargets,
    git_url: Option<&str>,
    commit_sha: Option<&str>,
) -> Result<()> {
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
        install_claude_plugin(dir, &claude_meta, paths, git_url, commit_sha)?;
    }

    // Install as native Antigravity plugin
    if targets.antigravity {
        if has_antigravity_manifest(dir) {
            install_antigravity_plugin(dir, &meta.name, paths)?;
        } else if !targets.pi && !targets.claude {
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
        InstallPaths {
            pi_skills: root.join("pi/skills"),
            pi_extensions: root.join("pi/extensions"),
            claude_plugins_cache: root.join("claude/plugins/cache"),
            claude_installed_json: root.join("claude/plugins/installed_plugins.json"),
            claude_skills: root.join("claude/skills"),
            antigravity_plugins: root.join("gemini/config/plugins"),
        }
    }

    #[test]
    fn install_targets_from_flags() {
        assert_eq!(
            InstallTargets::from_flags(false, false, false),
            InstallTargets {
                pi: true,
                claude: true,
                antigravity: true,
            }
        );
        assert_eq!(
            InstallTargets::from_flags(true, false, false),
            InstallTargets {
                pi: true,
                claude: false,
                antigravity: false,
            }
        );
        assert_eq!(
            InstallTargets::from_flags(false, true, false),
            InstallTargets {
                pi: false,
                claude: true,
                antigravity: false,
            }
        );
        assert_eq!(
            InstallTargets::from_flags(false, false, true),
            InstallTargets {
                pi: false,
                claude: false,
                antigravity: true,
            }
        );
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

        let targets = InstallTargets::from_flags(false, false, true);
        install_from_dir(src.path(), &plugin, &paths, targets, None, None).unwrap();

        assert!(paths
            .antigravity_plugins
            .join("banger-readme")
            .join(".antigravity-plugin")
            .join("plugin.json")
            .exists());
        assert!(!paths.pi_skills.exists());
        assert!(!paths.claude_plugins_cache.exists());

        // Re-installing replaces existing installation cleanly via staging swap
        fs::write(
            src.path().join(".antigravity-plugin").join("plugin.json"),
            r#"{"name":"banger-readme","version":"0.8.1"}"#,
        )
        .unwrap();
        install_from_dir(src.path(), &plugin, &paths, targets, None, None).unwrap();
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
        };

        install_from_dir(
            &plugin,
            &PluginType::PiSkill(meta),
            &paths,
            targets,
            None,
            None,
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
        let targets = InstallTargets::from_flags(true, false, false);

        install_from_dir(
            &plugin,
            &PluginType::PiSkill(meta),
            &paths,
            targets,
            None,
            None,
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
}
