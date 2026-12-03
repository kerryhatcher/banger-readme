use std::path::{Path, PathBuf};

/// Paths used by the installer for Pi, Claude Code, Antigravity, and Codex.
pub struct InstallPaths {
    /// Pi config root: ~/.pi/
    pub pi_root: PathBuf,
    /// Pi skills directory: ~/.pi/agent/skills/
    pub pi_skills: PathBuf,
    /// Pi extensions directory: ~/.pi/agent/extensions/
    pub pi_extensions: PathBuf,
    /// Claude Code config root: ~/.claude/
    pub claude_root: PathBuf,
    /// Claude Code plugins cache: ~/.claude/plugins/cache/
    pub claude_plugins_cache: PathBuf,
    /// Claude Code installed plugins registry: ~/.claude/plugins/installed_plugins.json
    pub claude_installed_json: PathBuf,
    /// Claude Code skills directory: ~/.claude/skills/
    pub claude_skills: PathBuf,
    /// Gemini / Antigravity config root: ~/.gemini/
    pub gemini_root: PathBuf,
    /// Antigravity global plugins directory: ~/.gemini/config/plugins/
    pub antigravity_plugins: PathBuf,
    /// Codex config root: $CODEX_HOME or ~/.codex/
    pub codex_home: PathBuf,
    /// Codex user-level skills directory: ~/.agents/skills/
    pub codex_skills: PathBuf,
}

/// Which supported coding agents were detected on the current machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedAgents {
    pub pi: bool,
    pub claude: bool,
    pub antigravity: bool,
    pub codex: bool,
}

impl DetectedAgents {
    pub fn names(self) -> Vec<&'static str> {
        let mut list = Vec::new();
        if self.pi {
            list.push("Pi");
        }
        if self.claude {
            list.push("Claude Code");
        }
        if self.antigravity {
            list.push("Antigravity");
        }
        if self.codex {
            list.push("Codex");
        }
        list
    }
}

impl InstallPaths {
    pub fn detect() -> Self {
        let home = dirs::home_dir().expect("Could not determine home directory");
        let codex_env = std::env::var_os("CODEX_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self::from_home(&home, codex_env)
    }

    pub fn from_home(home: &Path, codex_home_override: Option<PathBuf>) -> Self {
        let pi_root = home.join(".pi");
        let agent = pi_root.join("agent");
        let claude_root = home.join(".claude");
        let gemini_root = home.join(".gemini");
        let codex_home = codex_home_override.unwrap_or_else(|| home.join(".codex"));

        Self {
            pi_root,
            pi_skills: agent.join("skills"),
            pi_extensions: agent.join("extensions"),
            claude_plugins_cache: claude_root.join("plugins").join("cache"),
            claude_installed_json: claude_root.join("plugins").join("installed_plugins.json"),
            claude_skills: claude_root.join("skills"),
            claude_root,
            antigravity_plugins: gemini_root.join("config").join("plugins"),
            gemini_root,
            codex_home,
            codex_skills: home.join(".agents").join("skills"),
        }
    }

    /// Detect which coding agents are installed locally by checking known config
    /// directories and CLI binaries on `PATH`.
    pub fn detect_installed(&self) -> DetectedAgents {
        self.detect_installed_with(binary_on_path)
    }

    pub fn detect_installed_with<F>(&self, has_bin: F) -> DetectedAgents
    where
        F: Fn(&str) -> bool,
    {
        let pi = self.pi_root.is_dir() || has_bin("pi");
        let claude = self.claude_root.is_dir() || has_bin("claude");
        let antigravity = self.gemini_root.join("config").is_dir()
            || self.gemini_root.join("antigravity").is_dir()
            || self.gemini_root.join("antigravity-cli").is_dir()
            || self.gemini_root.join("antigravity-ide").is_dir()
            || has_bin("agy")
            || has_bin("antigravity");
        let codex = self.codex_home.is_dir() || has_bin("codex");

        DetectedAgents {
            pi,
            claude,
            antigravity,
            codex,
        }
    }
}

fn binary_on_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join(name);
        is_executable_file(&candidate)
            || (cfg!(windows) && is_executable_file(&dir.join(format!("{name}.exe"))))
    })
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn detect_installed_finds_nothing_on_empty_home() {
        let home = tempdir().unwrap();
        let paths = InstallPaths::from_home(home.path(), None);
        let detected = paths.detect_installed_with(|_| false);

        assert!(detected.names().is_empty());
    }

    #[test]
    fn detect_installed_uses_config_dirs_and_binaries() {
        let home = tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".gemini/antigravity-cli")).unwrap();
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();

        let paths = InstallPaths::from_home(home.path(), None);
        let detected = paths.detect_installed_with(|bin| bin == "pi");

        assert!(detected.pi);
        assert!(!detected.claude);
        assert!(detected.antigravity);
        assert!(detected.codex);
        assert_eq!(detected.names(), vec!["Pi", "Antigravity", "Codex"]);
    }

    #[test]
    fn detect_installed_respects_codex_home_override() {
        let home = tempdir().unwrap();
        let custom_codex = tempdir().unwrap();

        let paths = InstallPaths::from_home(home.path(), Some(custom_codex.path().to_path_buf()));
        let detected = paths.detect_installed_with(|_| false);

        assert!(detected.codex);
        assert!(!detected.pi);
        assert!(!detected.claude);
        assert!(!detected.antigravity);
    }

    #[test]
    fn detect_installed_includes_claude_and_detect_methods() {
        let home = tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".claude")).unwrap();
        let paths = InstallPaths::from_home(home.path(), None);
        let detected = paths.detect_installed_with(|_| false);
        assert_eq!(detected.names(), vec!["Claude Code"]);

        // Exercise real detect() / detect_installed() / binary_on_path()
        let real_paths = InstallPaths::detect();
        let _ = real_paths.detect_installed();
        assert!(!binary_on_path("rmb-definitely-nonexistent-binary-xyz"));
    }

    #[test]
    fn is_executable_file_distinguishes_files_and_permissions() {
        let dir = tempdir().unwrap();
        assert!(!is_executable_file(dir.path()));
        assert!(!is_executable_file(&dir.path().join("missing")));

        let file = dir.path().join("tool");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!is_executable_file(&file));
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_executable_file(&file));
        }
    }
}
