//! The shared `manifest.yaml` at the root of the skills repo.
//!
//! The manifest is the cross-machine source of truth for which skills
//! should be linked automatically (`auto_link: true`) and which are opt-in.
//! Optional named profiles adjust the auto-link set per machine: `include`
//! adds opt-in skills, `exclude` removes auto-link skills. Each machine
//! picks its profile in the local config file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::errors::UserError;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub skills: BTreeMap<String, SkillEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SkillEntry {
    #[serde(default)]
    pub auto_link: bool,
    /// Git URL this skill was imported from (`skillsync import`); used by
    /// `skillsync update` to re-fetch it. Absent for home-grown skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Subdirectory inside the source repo that holds the skill, when it
    /// was imported with `--path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// Branch of the source repo, when the skill was imported from a web
    /// URL that pinned one (e.g. .../tree/dev/...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
}

impl Manifest {
    pub fn new() -> Self {
        Manifest {
            version: 1,
            skills: BTreeMap::new(),
            profiles: BTreeMap::new(),
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        serde_yaml::from_str(text).context("could not parse manifest.yaml")
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        Self::parse(&text)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_yaml::to_string(self).context("could not serialize manifest")?;
        std::fs::write(path, text)
            .with_context(|| format!("could not write {}", path.display()))?;
        Ok(())
    }

    /// The set of skills that `sync` should keep linked on this machine:
    /// all `auto_link: true` skills, plus the active profile's `include`
    /// list, minus its `exclude` list.
    pub fn effective_auto_link(&self, profile: Option<&str>) -> Result<BTreeSet<String>> {
        let mut set: BTreeSet<String> = self
            .skills
            .iter()
            .filter(|(_, entry)| entry.auto_link)
            .map(|(name, _)| name.clone())
            .collect();

        if let Some(name) = profile {
            let profile = self.profiles.get(name).ok_or_else(|| {
                UserError(format!(
                    "profile '{name}' is set in your local config but not defined in manifest.yaml.\nAdd it under `profiles:` in the manifest, or remove `profile` from your config."
                ))
            })?;
            for include in &profile.include {
                set.insert(include.clone());
            }
            for exclude in &profile.exclude {
                set.remove(exclude);
            }
        }
        Ok(set)
    }

    /// Skill directories that exist in the repo's `skills/` but are not
    /// registered in the manifest. These are treated as `auto_link: false`,
    /// and commands print a warning suggesting how to register them.
    pub fn unregistered_skills(&self, repo_skills_dir: &Path) -> Result<Vec<String>> {
        let mut missing = Vec::new();
        for name in list_skill_dirs(repo_skills_dir)? {
            if !self.skills.contains_key(&name) {
                missing.push(name);
            }
        }
        Ok(missing)
    }
}

/// Names of the skill directories inside the repo's `skills/`, sorted.
pub fn list_skill_dirs(repo_skills_dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    if !repo_skills_dir.exists() {
        return Ok(names);
    }
    let entries = std::fs::read_dir(repo_skills_dir)
        .with_context(|| format!("could not read {}", repo_skills_dir.display()))?;
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    Ok(names)
}

/// Validate a skill name: lowercase alphanumeric segments joined by single
/// hyphens, e.g. `pdf-tricks`.
pub fn validate_skill_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(UserError(format!(
            "invalid skill name '{name}': use lowercase letters, digits and hyphens (e.g. pdf-tricks)"
        ))
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
version: 1
skills:
  pdf-tricks:
    auto_link: true
  laravel-conventions:
    auto_link: false
  work-only-skill:
    auto_link: true
profiles:
  work:
    include: [laravel-conventions]
  home:
    exclude: [work-only-skill]
";

    #[test]
    fn parses_the_documented_manifest_format() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        assert_eq!(manifest.version, 1);
        assert!(manifest.skills["pdf-tricks"].auto_link);
        assert!(!manifest.skills["laravel-conventions"].auto_link);
        assert_eq!(
            manifest.profiles["work"].include,
            vec!["laravel-conventions"]
        );
        assert_eq!(manifest.profiles["home"].exclude, vec!["work-only-skill"]);
    }

    #[test]
    fn auto_link_set_without_profile_is_just_the_auto_link_skills() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        let set = manifest.effective_auto_link(None).unwrap();
        let names: Vec<&str> = set.iter().map(String::as_str).collect();
        assert_eq!(names, vec!["pdf-tricks", "work-only-skill"]);
    }

    #[test]
    fn profile_include_adds_an_opt_in_skill() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        let set = manifest.effective_auto_link(Some("work")).unwrap();
        assert!(set.contains("laravel-conventions"));
        assert!(set.contains("pdf-tricks"));
    }

    #[test]
    fn profile_exclude_removes_an_auto_link_skill() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        let set = manifest.effective_auto_link(Some("home")).unwrap();
        assert!(!set.contains("work-only-skill"));
        assert!(set.contains("pdf-tricks"));
    }

    #[test]
    fn unknown_profile_is_a_user_error() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        let err = manifest.effective_auto_link(Some("nope")).unwrap_err();
        assert!(err.to_string().contains("profile 'nope'"));
    }

    #[test]
    fn skill_dir_missing_from_manifest_is_reported_as_unregistered() {
        let tmp = tempfile::tempdir().unwrap();
        let skills = tmp.path().join("skills");
        std::fs::create_dir_all(skills.join("pdf-tricks")).unwrap();
        std::fs::create_dir_all(skills.join("not-in-manifest")).unwrap();

        let manifest = Manifest::parse(SAMPLE).unwrap();
        let unregistered = manifest.unregistered_skills(&skills).unwrap();
        assert_eq!(unregistered, vec!["not-in-manifest"]);
    }

    #[test]
    fn manifest_without_profiles_section_parses() {
        let manifest = Manifest::parse("version: 1\nskills: {}\n").unwrap();
        assert!(manifest.profiles.is_empty());
        assert!(manifest.effective_auto_link(None).unwrap().is_empty());
    }

    #[test]
    fn manifest_without_source_fields_still_parses() {
        let manifest = Manifest::parse(SAMPLE).unwrap();
        assert_eq!(manifest.skills["pdf-tricks"].source, None);
        assert_eq!(manifest.skills["pdf-tricks"].source_path, None);
    }

    #[test]
    fn source_fields_round_trip_and_stay_off_unsourced_skills() {
        let mut manifest = Manifest::new();
        manifest.skills.insert(
            "imported".to_string(),
            SkillEntry {
                auto_link: true,
                source: Some("https://example.com/repo.git".to_string()),
                source_path: Some("skills/imported".to_string()),
                source_ref: Some("main".to_string()),
            },
        );
        manifest.skills.insert(
            "home-grown".to_string(),
            SkillEntry {
                auto_link: true,
                ..Default::default()
            },
        );

        let text = serde_yaml::to_string(&manifest).unwrap();
        let back = Manifest::parse(&text).unwrap();
        assert_eq!(
            back.skills["imported"].source.as_deref(),
            Some("https://example.com/repo.git")
        );
        assert_eq!(
            back.skills["imported"].source_path.as_deref(),
            Some("skills/imported")
        );
        assert_eq!(back.skills["imported"].source_ref.as_deref(), Some("main"));
        // Skills without a source must not get source keys in the YAML.
        let home_grown_section = text.split("home-grown:").nth(1).unwrap();
        let before_next_key = home_grown_section.split("imported:").next().unwrap();
        assert!(!before_next_key.contains("source"), "yaml was: {text}");
    }

    #[test]
    fn skill_names_are_validated() {
        assert!(validate_skill_name("pdf-tricks").is_ok());
        assert!(validate_skill_name("a2z").is_ok());
        assert!(validate_skill_name("PDF").is_err());
        assert!(validate_skill_name("has space").is_err());
        assert!(validate_skill_name("-leading").is_err());
        assert!(validate_skill_name("trailing-").is_err());
        assert!(validate_skill_name("double--hyphen").is_err());
        assert!(validate_skill_name("").is_err());
        assert!(validate_skill_name("../escape").is_err());
    }
}
