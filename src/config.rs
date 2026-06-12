//! Machine-local configuration.
//!
//! Stored at `~/.config/skillsync/config.toml` (or under `$XDG_CONFIG_HOME`
//! if set). It records where the skills repo lives on this machine, where
//! the Claude skills directory is, and which manifest profile (if any) is
//! active.
//!
//! Every path can be overridden, with this precedence (highest wins):
//!
//! 1. command-line flag (`--repo`, `--skills-dir`)
//! 2. environment variable (`SKILLSYNC_REPO`, `SKILLSYNC_SKILLS_DIR`)
//! 3. the config file
//! 4. built-in default (`~/.claude-skills`, `~/.claude/skills`)

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::errors::UserError;

pub const ENV_REPO: &str = "SKILLSYNC_REPO";
pub const ENV_SKILLS_DIR: &str = "SKILLSYNC_SKILLS_DIR";

/// The on-disk shape of `config.toml`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FileConfig {
    pub repo_path: Option<PathBuf>,
    pub claude_skills_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// Fully resolved settings used by every command.
#[derive(Debug, Clone)]
pub struct Settings {
    pub repo_path: PathBuf,
    pub skills_dir: PathBuf,
    pub profile: Option<String>,
}

impl Settings {
    /// The `skills/` directory inside the repo.
    pub fn repo_skills_dir(&self) -> PathBuf {
        self.repo_path.join("skills")
    }

    /// The `manifest.yaml` file inside the repo.
    pub fn manifest_path(&self) -> PathBuf {
        self.repo_path.join("manifest.yaml")
    }
}

/// Pick the first value that is set: flag beats env beats file beats default.
///
/// This is a pure function so the precedence rules can be unit tested
/// without touching real environment variables.
pub fn resolve_path(
    flag: Option<PathBuf>,
    env: Option<PathBuf>,
    file: Option<PathBuf>,
    default: PathBuf,
) -> PathBuf {
    flag.or(env).or(file).unwrap_or(default)
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .context("HOME environment variable is not set")
}

/// Path of the config file: `$XDG_CONFIG_HOME/skillsync/config.toml`,
/// falling back to `~/.config/skillsync/config.toml`.
pub fn config_file_path() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => home_dir()?.join(".config"),
    };
    Ok(base.join("skillsync").join("config.toml"))
}

pub fn read_file_config(path: &Path) -> Result<FileConfig> {
    if !path.exists() {
        return Ok(FileConfig::default());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("could not read config file {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("could not parse {}", path.display()))
}

pub fn write_file_config(path: &Path, config: &FileConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let text = toml::to_string_pretty(config).context("could not serialize config")?;
    std::fs::write(path, text)
        .with_context(|| format!("could not write config file {}", path.display()))?;
    Ok(())
}

/// Resolve settings for commands that need an existing repo (everything
/// except `init`). Fails with a hint to run `skillsync init` when the
/// repo cannot be found.
pub fn load_settings(
    repo_flag: Option<PathBuf>,
    skills_dir_flag: Option<PathBuf>,
) -> Result<Settings> {
    let file = read_file_config(&config_file_path()?)?;
    let home = home_dir()?;

    let repo_path = resolve_path(
        repo_flag,
        env_path(ENV_REPO),
        file.repo_path,
        home.join(".claude-skills"),
    );
    let skills_dir = resolve_path(
        skills_dir_flag,
        env_path(ENV_SKILLS_DIR),
        file.claude_skills_dir,
        home.join(".claude").join("skills"),
    );

    if !repo_path.join(".git").exists() {
        return Err(UserError(format!(
            "skills repo not found at {}.\nRun `skillsync init <git-url>` first, or point at the right place with --repo / {ENV_REPO}.",
            repo_path.display()
        ))
        .into());
    }

    // Canonicalize so symlink targets are stable absolute paths (and so
    // comparisons work on macOS where /var is itself a symlink).
    let repo_path = repo_path
        .canonicalize()
        .with_context(|| format!("could not resolve {}", repo_path.display()))?;

    Ok(Settings {
        repo_path,
        skills_dir,
        profile: file.profile,
    })
}

/// Resolve the repo path and skills dir for `init`, where the config file
/// does not exist yet. `path_flag` is init's own `--path`.
pub fn initial_paths(
    path_flag: Option<PathBuf>,
    repo_flag: Option<PathBuf>,
    skills_dir_flag: Option<PathBuf>,
) -> Result<(PathBuf, PathBuf)> {
    let home = home_dir()?;
    let repo_path = resolve_path(
        path_flag.or(repo_flag),
        env_path(ENV_REPO),
        None,
        home.join(".claude-skills"),
    );
    let skills_dir = resolve_path(
        skills_dir_flag,
        env_path(ENV_SKILLS_DIR),
        None,
        home.join(".claude").join("skills"),
    );
    Ok((repo_path, skills_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn flag_beats_env_file_and_default() {
        let got = resolve_path(
            Some(p("/from-flag")),
            Some(p("/from-env")),
            Some(p("/from-file")),
            p("/default"),
        );
        assert_eq!(got, p("/from-flag"));
    }

    #[test]
    fn env_beats_file_and_default_when_no_flag() {
        let got = resolve_path(
            None,
            Some(p("/from-env")),
            Some(p("/from-file")),
            p("/default"),
        );
        assert_eq!(got, p("/from-env"));
    }

    #[test]
    fn file_beats_default_when_no_flag_or_env() {
        let got = resolve_path(None, None, Some(p("/from-file")), p("/default"));
        assert_eq!(got, p("/from-file"));
    }

    #[test]
    fn default_used_when_nothing_else_is_set() {
        let got = resolve_path(None, None, None, p("/default"));
        assert_eq!(got, p("/default"));
    }

    #[test]
    fn config_file_round_trips_through_toml() {
        let config = FileConfig {
            repo_path: Some(p("/home/user/.claude-skills")),
            claude_skills_dir: Some(p("/home/user/.claude/skills")),
            profile: Some("work".to_string()),
        };
        let text = toml::to_string_pretty(&config).unwrap();
        let back: FileConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.repo_path, config.repo_path);
        assert_eq!(back.claude_skills_dir, config.claude_skills_dir);
        assert_eq!(back.profile, config.profile);
    }

    #[test]
    fn config_file_profile_is_optional() {
        let back: FileConfig = toml::from_str("repo_path = \"/r\"\n").unwrap();
        assert_eq!(back.repo_path, Some(p("/r")));
        assert_eq!(back.profile, None);
    }
}
