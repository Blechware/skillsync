//! `skillsync import <git-url> [--name N] [--path SUBDIR] [--no-auto-link]`
//!
//! Vendors a skill from another git repository: shallow-clones the URL,
//! copies the skill content into the repo's `skills/` (snapshot - your
//! repo stays the source of truth), and records the URL in the manifest
//! so `skillsync update` can re-fetch it later.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::Settings;
use crate::git;
use crate::manifest::{validate_skill_name, Manifest, SkillEntry};
use crate::skillmd;
use crate::user_bail;

pub fn run(
    settings: &Settings,
    url: &str,
    name_flag: Option<&str>,
    sub_path: Option<&str>,
    auto_link: bool,
) -> Result<()> {
    let tmp = tempfile::tempdir().context("could not create a temporary directory")?;
    let clone_dir = tmp.path().join("import");

    println!("Fetching {url} ...");
    let clone = git::clone_shallow(url, &clone_dir)?;
    if !clone.success {
        user_bail!(
            "could not clone {url}:\n  {}\nCheck the URL and your access rights.",
            clone.stderr.trim().replace('\n', "\n  ")
        );
    }

    let source_dir = match sub_path {
        Some(sub) => clone_dir.join(sub),
        None => clone_dir.clone(),
    };
    if !source_dir.join("SKILL.md").is_file() {
        let mut message = match sub_path {
            Some(sub) => format!("no SKILL.md at '{sub}' inside {url}."),
            None => format!("no SKILL.md at the root of {url}."),
        };
        let candidates = find_skill_dirs(&clone_dir);
        if candidates.is_empty() {
            message.push_str("\nThe repo does not appear to contain a skill.");
        } else {
            message.push_str("\nSkills found in the repo - import one with --path:");
            for candidate in candidates {
                message.push_str(&format!("\n  skillsync import {url} --path {candidate}"));
            }
        }
        user_bail!("{message}");
    }

    let name = match name_flag {
        Some(name) => name.to_string(),
        None => skillmd::frontmatter_field(&source_dir, "name")
            .unwrap_or_else(|| derived_name(url, sub_path)),
    };
    if validate_skill_name(&name).is_err() {
        user_bail!(
            "derived skill name '{name}' is not valid (lowercase letters, digits, hyphens).\nPass one explicitly: skillsync import {url} --name <name>"
        );
    }

    let dest = settings.repo_skills_dir().join(&name);
    if dest.exists() {
        user_bail!(
            "a skill named '{name}' already exists in the repo.\nUse `skillsync update {name}` to refresh it from its source, or import under a different name with --name."
        );
    }

    crate::fsutil::copy_dir_recursive(&source_dir, &dest, &[".git"])?;

    let manifest_path = settings.manifest_path();
    let mut manifest = Manifest::load(&manifest_path)?;
    manifest.skills.insert(
        name.clone(),
        SkillEntry {
            auto_link,
            source: Some(url.to_string()),
            source_path: sub_path.map(str::to_string),
        },
    );
    manifest.save(&manifest_path)?;

    crate::commands::link::link(settings, &name)?;

    println!("Imported '{name}' from {url} (auto_link: {auto_link}).");
    println!("Refresh it later with `skillsync update {name}`. Run `skillsync push` to share it.");
    Ok(())
}

/// Fallback skill name: the last path segment of `--path` when given,
/// otherwise the repo name from the URL (".git" suffix stripped).
fn derived_name(url: &str, sub_path: Option<&str>) -> String {
    if let Some(sub) = sub_path {
        if let Some(last) = Path::new(sub).file_name().and_then(|n| n.to_str()) {
            return last.to_string();
        }
    }
    url.trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".git")
        .to_string()
}

/// Directories inside the clone (up to 3 levels deep) that contain a
/// SKILL.md, as relative paths - used to suggest `--path` values.
fn find_skill_dirs(clone_dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    walk(clone_dir, clone_dir, 3, &mut found);
    found.sort();
    found.truncate(10);
    return found;

    fn walk(root: &Path, dir: &Path, depth_left: u32, found: &mut Vec<String>) {
        if depth_left == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || entry.file_name() == ".git" {
                continue;
            }
            if path.join("SKILL.md").is_file() {
                if let Ok(rel) = path.strip_prefix(root) {
                    found.push(rel.to_string_lossy().into_owned());
                }
            } else {
                walk(root, &path, depth_left - 1, found);
            }
        }
    }
}

/// Locate the skill content inside a fresh clone, shared with `update`.
pub fn source_dir_in_clone(clone_dir: &Path, sub_path: Option<&str>) -> PathBuf {
    match sub_path {
        Some(sub) => clone_dir.join(sub),
        None => clone_dir.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::derived_name;

    #[test]
    fn name_comes_from_the_url_repo_segment() {
        assert_eq!(
            derived_name("https://github.com/foo/pdf-tricks", None),
            "pdf-tricks"
        );
        assert_eq!(
            derived_name("https://github.com/foo/pdf-tricks.git", None),
            "pdf-tricks"
        );
        assert_eq!(
            derived_name("git@github.com:foo/pdf-tricks.git", None),
            "pdf-tricks"
        );
        assert_eq!(derived_name("/local/path/pdf-tricks/", None), "pdf-tricks");
    }

    #[test]
    fn name_comes_from_the_subdir_when_path_is_given() {
        assert_eq!(
            derived_name(
                "https://github.com/foo/collection",
                Some("skills/pdf-tricks")
            ),
            "pdf-tricks"
        );
    }
}
