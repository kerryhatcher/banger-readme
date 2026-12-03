use std::path::PathBuf;

/// Paths used by the installer for Pi, Claude Code, and Antigravity plugin directories.
pub struct InstallPaths {
    /// Pi skills directory: ~/.pi/agent/skills/
    pub pi_skills: PathBuf,
    /// Pi extensions directory: ~/.pi/agent/extensions/
    pub pi_extensions: PathBuf,
    /// Claude Code plugins cache: ~/.claude/plugins/cache/
    pub claude_plugins_cache: PathBuf,
    /// Claude Code installed plugins registry: ~/.claude/plugins/installed_plugins.json
    pub claude_installed_json: PathBuf,
    /// Claude Code skills directory: ~/.claude/skills/
    pub claude_skills: PathBuf,
    /// Antigravity global plugins directory: ~/.gemini/config/plugins/
    pub antigravity_plugins: PathBuf,
}

impl InstallPaths {
    pub fn detect() -> Self {
        let home = dirs::home_dir().expect("Could not determine home directory");
        let agent = home.join(".pi").join("agent");

        Self {
            pi_skills: agent.join("skills"),
            pi_extensions: agent.join("extensions"),
            claude_plugins_cache: home.join(".claude").join("plugins").join("cache"),
            claude_installed_json: home
                .join(".claude")
                .join("plugins")
                .join("installed_plugins.json"),
            claude_skills: home.join(".claude").join("skills"),
            antigravity_plugins: home.join(".gemini").join("config").join("plugins"),
        }
    }
}
