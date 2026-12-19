//! Machine-local configuration.
//!
//! Stored at `~/.config/skillsync/config.toml` (or under `$XDG_CONFIG_HOME`
//! if set). It records where the skills repo lives on this machine, which
//! agent harnesses ("targets") are enabled, where each target's skills
//! directory is, and which manifest profile (if any) is active.
//!
//! Every path can be overridden, with this precedence (highest wins):
//!
//! 1. command-line flag (`--repo`, `--skills-dir`, `--opencode-skills-dir`)
//! 2. environment variable (`SKILLSYNC_REPO`, `SKILLSYNC_SKILLS_DIR`,
//!    `SKILLSYNC_OPENCODE_SKILLS_DIR`)
//! 3. the config file
//! 4. built-in default (`~/.claude-skills`, `~/.claude/skills`,
//!    `$XDG_CONFIG_HOME/opencode/skills` or `~/.config/opencode/skills`)

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::errors::UserError;

pub const ENV_REPO: &str = "SKILLSYNC_REPO";
pub const ENV_SKILLS_DIR: &str = "SKILLSYNC_SKILLS_DIR";
pub const ENV_OPENCODE_SKILLS_DIR: &str = "SKILLSYNC_OPENCODE_SKILLS_DIR";

/// Human-readable list of valid target names, used in error messages.
pub const VALID_TARGETS: &str = "claude, opencode";

/// An agent harness whose native skills directory skillsync can manage.
///
/// The declaration order (`Claude` before `Opencode`) is the canonical
/// order used everywhere targets are reported and reconciled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Harness {
    Claude,
    Opencode,
}

impl Harness {
    /// The name used in the config file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Harness::Claude => "claude",
            Harness::Opencode => "opencode",
        }
    }

    /// Parse a target name; unknown names are a user-correctable error.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "claude" => Ok(Harness::Claude),
            "opencode" => Ok(Harness::Opencode),
            other => Err(UserError(format!(
                "unknown target '{other}'. Valid targets: {VALID_TARGETS}.\nPass `--target claude` or `--target opencode` (or edit `targets` in your config file), then try again."
            ))
            .into()),
        }
    }

    /// The harness's skills directory inside a project, relative to the
    /// project root.
    pub fn project_dir(self) -> &'static str {
        match self {
            Harness::Claude => ".claude/skills",
            Harness::Opencode => ".opencode/skills",
        }
    }
}

/// Parse target names, deduplicating and sorting into canonical order.
pub fn parse_targets(names: &[String]) -> Result<Vec<Harness>> {
    let mut harnesses: BTreeSet<Harness> = BTreeSet::new();
    for name in names {
        harnesses.insert(Harness::parse(name)?);
    }
    Ok(harnesses.into_iter().collect())
}

/// Enabled harnesses from the config file's `targets`. An absent list keeps
/// the historical Claude-only default.
pub fn enabled_harnesses(file_targets: Option<&[String]>) -> Result<Vec<Harness>> {
    match file_targets {
        None => Ok(vec![Harness::Claude]),
        Some(names) => parse_targets(names),
    }
}

/// The on-disk shape of `config.toml`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct FileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_skills_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_skills_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub targets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// One enabled harness and the resolved skills directory links go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSettings {
    pub harness: Harness,
    pub skills_dir: PathBuf,
}

/// Fully resolved settings used by every command.
#[derive(Debug, Clone)]
pub struct Settings {
    pub repo_path: PathBuf,
    pub targets: Vec<TargetSettings>,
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

    /// Pick the targets a command should act on. An empty request means
    /// every enabled target; an explicit list must name enabled targets.
    /// The result is deduplicated and kept in canonical order.
    pub fn selected_targets(&self, requested: &[String]) -> Result<Vec<&TargetSettings>> {
        if requested.is_empty() {
            return Ok(self.targets.iter().collect());
        }
        let wanted: BTreeSet<Harness> = parse_targets(requested)?.into_iter().collect();
        let enabled: Vec<Harness> = self.targets.iter().map(|t| t.harness).collect();
        for harness in &wanted {
            if !enabled.contains(harness) {
                return Err(target_not_enabled_error(*harness, &enabled).into());
            }
        }
        Ok(self
            .targets
            .iter()
            .filter(|t| wanted.contains(&t.harness))
            .collect())
    }
}

/// Error for selecting an override/target that is not enabled in config.
pub fn target_not_enabled_error(harness: Harness, enabled: &[Harness]) -> UserError {
    let enabled_names: Vec<&str> = enabled.iter().map(|h| h.name()).collect();
    let enabled_display = if enabled_names.is_empty() {
        "(none)".to_string()
    } else {
        enabled_names.join(", ")
    };
    let name = harness.name();
    UserError(format!(
        "target '{name}' is not enabled in your local config (enabled targets: {enabled_display}).\nEnable it with `skillsync init <git-url> --target {name}`, or add \"{name}\" to `targets` in ~/.config/skillsync/config.toml, then run the command again."
    ))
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

fn xdg_config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Path of the config file: `$XDG_CONFIG_HOME/skillsync/config.toml`,
/// falling back to `~/.config/skillsync/config.toml`.
pub fn config_file_path() -> Result<PathBuf> {
    let base = match xdg_config_home() {
        Some(dir) => dir,
        None => home_dir()?.join(".config"),
    };
    Ok(base.join("skillsync").join("config.toml"))
}

pub fn default_claude_skills_dir(home: &Path) -> PathBuf {
    home.join(".claude").join("skills")
}

/// Default OpenCode native skills directory: `$XDG_CONFIG_HOME/opencode/skills`
/// when XDG_CONFIG_HOME is set, otherwise `~/.config/opencode/skills`.
pub fn default_opencode_skills_dir(home: &Path, xdg_config_home: Option<&Path>) -> PathBuf {
    match xdg_config_home {
        Some(xdg) => xdg.join("opencode").join("skills"),
        None => home.join(".config").join("opencode").join("skills"),
    }
}

/// Resolve the OpenCode skills dir with the usual precedence:
/// flag > env > config file > default (XDG-aware).
pub fn resolve_opencode_skills_dir(
    flag: Option<PathBuf>,
    env: Option<PathBuf>,
    file: Option<PathBuf>,
    home: &Path,
    xdg_config_home: Option<&Path>,
) -> PathBuf {
    let default = default_opencode_skills_dir(home, xdg_config_home);
    resolve_path(flag, env, file, default)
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

fn resolve_target_dir(
    harness: Harness,
    skills_dir_flag: &Option<PathBuf>,
    opencode_skills_dir_flag: &Option<PathBuf>,
    file: &FileConfig,
    home: &Path,
    xdg: Option<&Path>,
) -> PathBuf {
    match harness {
        Harness::Claude => resolve_path(
            skills_dir_flag.clone(),
            env_path(ENV_SKILLS_DIR),
            file.claude_skills_dir.clone(),
            default_claude_skills_dir(home),
        ),
        Harness::Opencode => resolve_opencode_skills_dir(
            opencode_skills_dir_flag.clone(),
            env_path(ENV_OPENCODE_SKILLS_DIR),
            file.opencode_skills_dir.clone(),
            home,
            xdg,
        ),
    }
}

/// Resolve settings for commands that need an existing repo (everything
/// except `init`). Fails with a hint to run `skillsync init` when the
/// repo cannot be found.
pub fn load_settings(
    repo_flag: Option<PathBuf>,
    skills_dir_flag: Option<PathBuf>,
    opencode_skills_dir_flag: Option<PathBuf>,
) -> Result<Settings> {
    let file = read_file_config(&config_file_path()?)?;
    let home = home_dir()?;
    let xdg = xdg_config_home();

    let harnesses = enabled_harnesses(file.targets.as_deref())?;
    if opencode_skills_dir_flag.is_some() && !harnesses.contains(&Harness::Opencode) {
        return Err(target_not_enabled_error(Harness::Opencode, &harnesses).into());
    }

    let repo_path = resolve_path(
        repo_flag,
        env_path(ENV_REPO),
        file.repo_path.clone(),
        home.join(".claude-skills"),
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

    let targets = harnesses
        .iter()
        .map(|&harness| TargetSettings {
            harness,
            skills_dir: resolve_target_dir(
                harness,
                &skills_dir_flag,
                &opencode_skills_dir_flag,
                &file,
                &home,
                xdg.as_deref(),
            ),
        })
        .collect();

    Ok(Settings {
        repo_path,
        targets,
        profile: file.profile,
    })
}

/// Everything `init` resolved before cloning the repo, including the exact
/// config file it will persist.
pub struct InitConfig {
    pub repo_path: PathBuf,
    pub targets: Vec<TargetSettings>,
    pub profile: Option<String>,
    pub file_config: FileConfig,
}

/// Resolve the repo path, enabled targets, and target skills dirs for `init`.
///
/// If a config file already exists, omitted flags preserve its targets,
/// profile, repo path, and per-target directory overrides.
pub fn resolve_init(
    path_flag: Option<PathBuf>,
    repo_flag: Option<PathBuf>,
    skills_dir_flag: Option<PathBuf>,
    opencode_skills_dir_flag: Option<PathBuf>,
    profile_flag: Option<String>,
    target_names: &[String],
) -> Result<InitConfig> {
    let file = read_file_config(&config_file_path()?)?;
    let home = home_dir()?;
    let xdg = xdg_config_home();

    let repo_path = resolve_path(
        path_flag.or(repo_flag),
        env_path(ENV_REPO),
        file.repo_path.clone(),
        home.join(".claude-skills"),
    );

    let harnesses = if target_names.is_empty() {
        enabled_harnesses(file.targets.as_deref())?
    } else {
        parse_targets(target_names)?
    };

    if opencode_skills_dir_flag.is_some() && !harnesses.contains(&Harness::Opencode) {
        return Err(target_not_enabled_error(Harness::Opencode, &harnesses).into());
    }

    let profile = profile_flag.or(file.profile.clone());

    let claude_enabled = harnesses.contains(&Harness::Claude);
    let opencode_enabled = harnesses.contains(&Harness::Opencode);

    let claude_dir = resolve_path(
        skills_dir_flag,
        env_path(ENV_SKILLS_DIR),
        file.claude_skills_dir.clone(),
        default_claude_skills_dir(&home),
    );
    let opencode_dir = resolve_opencode_skills_dir(
        opencode_skills_dir_flag,
        env_path(ENV_OPENCODE_SKILLS_DIR),
        file.opencode_skills_dir.clone(),
        &home,
        xdg.as_deref(),
    );

    // Persist resolved dirs for enabled targets; preserve existing overrides
    // for disabled targets so re-enabling later keeps them.
    let file_claude_dir = if claude_enabled {
        Some(claude_dir.clone())
    } else {
        file.claude_skills_dir.clone()
    };
    let file_opencode_dir = if opencode_enabled {
        Some(opencode_dir.clone())
    } else {
        file.opencode_skills_dir.clone()
    };

    let targets: Vec<TargetSettings> = harnesses
        .iter()
        .map(|&harness| TargetSettings {
            harness,
            skills_dir: match harness {
                Harness::Claude => claude_dir.clone(),
                Harness::Opencode => opencode_dir.clone(),
            },
        })
        .collect();

    let persisted_targets: Vec<String> = harnesses.iter().map(|h| h.name().to_string()).collect();
    let file_config = FileConfig {
        repo_path: Some(repo_path.clone()),
        claude_skills_dir: file_claude_dir,
        opencode_skills_dir: file_opencode_dir,
        targets: Some(persisted_targets),
        profile: profile.clone(),
    };

    Ok(InitConfig {
        repo_path,
        targets,
        profile,
        file_config,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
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
            opencode_skills_dir: Some(p("/home/user/.config/opencode/skills")),
            targets: Some(names(&["claude", "opencode"])),
            profile: Some("work".to_string()),
        };
        let text = toml::to_string_pretty(&config).unwrap();
        let back: FileConfig = toml::from_str(&text).unwrap();
        assert_eq!(back.repo_path, config.repo_path);
        assert_eq!(back.claude_skills_dir, config.claude_skills_dir);
        assert_eq!(back.opencode_skills_dir, config.opencode_skills_dir);
        assert_eq!(back.targets, config.targets);
        assert_eq!(back.profile, config.profile);
    }

    #[test]
    fn config_file_profile_is_optional() {
        let back: FileConfig = toml::from_str("repo_path = \"/r\"\n").unwrap();
        assert_eq!(back.repo_path, Some(p("/r")));
        assert_eq!(back.profile, None);
        assert_eq!(back.targets, None);
        assert_eq!(back.opencode_skills_dir, None);
    }

    #[test]
    fn old_config_without_targets_defaults_to_claude_only() {
        let back: FileConfig = toml::from_str("repo_path = \"/r\"\n").unwrap();
        assert_eq!(
            enabled_harnesses(back.targets.as_deref()).unwrap(),
            vec![Harness::Claude]
        );
    }

    #[test]
    fn target_list_is_deduplicated_and_sorted_into_canonical_order() {
        let parsed = parse_targets(&names(&["opencode", "claude", "opencode"])).unwrap();
        assert_eq!(parsed, vec![Harness::Claude, Harness::Opencode]);
    }

    #[test]
    fn unknown_target_is_a_user_error_naming_valid_targets() {
        let err = Harness::parse("cursor").unwrap_err();
        assert!(err.is::<UserError>());
        let message = err.to_string();
        assert!(message.contains("unknown target 'cursor'"), "{message}");
        assert!(message.contains("claude, opencode"), "{message}");
    }

    #[test]
    fn opencode_default_uses_xdg_config_home_when_set() {
        let got =
            default_opencode_skills_dir(Path::new("/home/u"), Some(Path::new("/home/u/.xdg")));
        assert_eq!(got, p("/home/u/.xdg/opencode/skills"));
    }

    #[test]
    fn opencode_default_falls_back_to_dot_config() {
        let got = default_opencode_skills_dir(Path::new("/home/u"), None);
        assert_eq!(got, p("/home/u/.config/opencode/skills"));
    }

    #[test]
    fn opencode_dir_precedence_is_flag_then_env_then_file_then_default() {
        let home = Path::new("/home/u");
        let xdg = Some(Path::new("/xdg"));

        let got = resolve_opencode_skills_dir(
            Some(p("/flag")),
            Some(p("/env")),
            Some(p("/file")),
            home,
            xdg,
        );
        assert_eq!(got, p("/flag"));

        let got = resolve_opencode_skills_dir(None, Some(p("/env")), Some(p("/file")), home, xdg);
        assert_eq!(got, p("/env"));

        let got = resolve_opencode_skills_dir(None, None, Some(p("/file")), home, xdg);
        assert_eq!(got, p("/file"));

        let got = resolve_opencode_skills_dir(None, None, None, home, xdg);
        assert_eq!(got, p("/xdg/opencode/skills"));

        let got = resolve_opencode_skills_dir(None, None, None, home, None);
        assert_eq!(got, p("/home/u/.config/opencode/skills"));
    }

    #[test]
    fn selected_targets_reject_known_but_disabled_target() {
        let settings = Settings {
            repo_path: p("/repo"),
            targets: vec![TargetSettings {
                harness: Harness::Claude,
                skills_dir: p("/claude"),
            }],
            profile: None,
        };
        let err = settings
            .selected_targets(&names(&["opencode"]))
            .unwrap_err();
        assert!(err.is::<UserError>());
        let message = err.to_string();
        assert!(message.contains("target 'opencode'"), "{message}");
        assert!(message.contains("claude"), "{message}");
    }

    #[test]
    fn selected_targets_empty_request_returns_all_in_canonical_order() {
        let settings = Settings {
            repo_path: p("/repo"),
            targets: vec![
                TargetSettings {
                    harness: Harness::Claude,
                    skills_dir: p("/claude"),
                },
                TargetSettings {
                    harness: Harness::Opencode,
                    skills_dir: p("/opencode"),
                },
            ],
            profile: None,
        };
        let all = settings.selected_targets(&[]).unwrap();
        assert_eq!(
            all.iter().map(|t| t.harness).collect::<Vec<_>>(),
            vec![Harness::Claude, Harness::Opencode]
        );
        let narrowed = settings
            .selected_targets(&names(&["opencode", "opencode"]))
            .unwrap();
        assert_eq!(
            narrowed.iter().map(|t| t.harness).collect::<Vec<_>>(),
            vec![Harness::Opencode]
        );
    }
}
