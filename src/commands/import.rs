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
    sub_path_flag: Option<&str>,
    auto_link: bool,
) -> Result<()> {
    // Accept pasted GitHub/GitLab web URLs (".../blob/main/skills/foo/SKILL.md")
    // as well as plain clone URLs: derive the clone URL, branch, and
    // subdirectory from the web form. An explicit --path wins.
    let parsed = parse_source_url(url);
    let clone_url = parsed.clone_url;
    let sub_path: Option<String> = match sub_path_flag {
        Some(flag) => Some(flag.to_string()),
        None => parsed.sub_path,
    };
    let branch = parsed.branch;
    if clone_url != url {
        println!(
            "Detected a web URL; using repo {clone_url}{}{}",
            branch
                .as_deref()
                .map(|b| format!(" (branch {b})"))
                .unwrap_or_default(),
            sub_path
                .as_deref()
                .map(|p| format!(" with --path {p}"))
                .unwrap_or_default()
        );
    }

    let tmp = tempfile::tempdir().context("could not create a temporary directory")?;
    let clone_dir = tmp.path().join("import");

    println!("Fetching {clone_url} ...");
    let clone = git::clone_shallow(&clone_url, &clone_dir, branch.as_deref())?;
    if !clone.success {
        user_bail!(
            "could not clone {clone_url}:\n  {}\nCheck the URL and your access rights.",
            clone.stderr.trim().replace('\n', "\n  ")
        );
    }

    let source_dir = source_dir_in_clone(&clone_dir, sub_path.as_deref());
    if !source_dir.join("SKILL.md").is_file() {
        let mut message = match &sub_path {
            Some(sub) => format!("no SKILL.md at '{sub}' inside {clone_url}."),
            None => format!("no SKILL.md at the root of {clone_url}."),
        };
        let candidates = find_skill_dirs(&clone_dir);
        if candidates.is_empty() {
            message.push_str("\nThe repo does not appear to contain a skill.");
        } else {
            message.push_str("\nSkills found in the repo - import one with --path:");
            for candidate in candidates {
                message.push_str(&format!(
                    "\n  skillsync import {clone_url} --path {candidate}"
                ));
            }
        }
        user_bail!("{message}");
    }

    let name = match name_flag {
        Some(name) => name.to_string(),
        None => skillmd::frontmatter_field(&source_dir, "name")
            .unwrap_or_else(|| derived_name(&clone_url, sub_path.as_deref())),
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
            source: Some(clone_url.clone()),
            source_path: sub_path,
            source_ref: branch,
        },
    );
    manifest.save(&manifest_path)?;

    crate::commands::link::link(settings, &name, &[])?;

    println!("Imported '{name}' from {clone_url} (auto_link: {auto_link}).");
    println!("Refresh it later with `skillsync update {name}`. Run `skillsync push` to share it.");
    Ok(())
}

/// A user-supplied source URL, normalized for cloning.
pub struct ParsedSource {
    pub clone_url: String,
    pub sub_path: Option<String>,
    pub branch: Option<String>,
}

/// Turn GitHub/GitLab *web* URLs into clone URL + branch + subdirectory:
///
/// `https://github.com/user/repo/blob/main/skills/foo/SKILL.md`
/// becomes clone URL `https://github.com/user/repo`, branch `main`,
/// sub_path `skills/foo`. Handles `blob` and `tree` forms, GitLab's
/// `/-/blob/` variant, and strips a trailing `SKILL.md` filename.
/// Anything that does not match passes through unchanged.
pub fn parse_source_url(url: &str) -> ParsedSource {
    let passthrough = ParsedSource {
        clone_url: url.to_string(),
        sub_path: None,
        branch: None,
    };
    let Some(stripped) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return passthrough;
    };
    let scheme = if url.starts_with("http://") {
        "http"
    } else {
        "https"
    };
    let segments: Vec<&str> = stripped.trim_end_matches('/').split('/').collect();
    // host / user / repo [/ -] / blob|tree / <ref> / <path...>
    if segments.len() < 3 {
        return passthrough;
    }
    let (host, user, repo) = (segments[0], segments[1], segments[2]);
    let mut idx = 3;
    if segments.get(idx) == Some(&"-") {
        idx += 1; // GitLab inserts "/-/" before blob/tree
    }
    let marker = segments.get(idx);
    if marker != Some(&"blob") && marker != Some(&"tree") {
        return passthrough;
    }
    let Some(branch) = segments.get(idx + 1) else {
        return passthrough;
    };
    let mut path: Vec<&str> = segments[idx + 2..].to_vec();
    if path.last() == Some(&"SKILL.md") {
        path.pop();
    }
    ParsedSource {
        clone_url: format!("{scheme}://{host}/{user}/{repo}"),
        sub_path: (!path.is_empty()).then(|| path.join("/")),
        branch: Some(branch.to_string()),
    }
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

/// Directories inside the clone (up to 4 levels deep, enough for nested
/// collections like `skills/productivity/grill-me`) that contain a
/// SKILL.md, as relative paths - used to suggest `--path` values.
fn find_skill_dirs(clone_dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    walk(clone_dir, clone_dir, 4, &mut found);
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
    use super::{derived_name, parse_source_url};

    #[test]
    fn github_blob_url_with_nested_path_is_split_into_repo_branch_and_path() {
        let parsed = parse_source_url(
            "https://github.com/mattpocock/skills/blob/main/skills/productivity/grill-me/SKILL.md",
        );
        assert_eq!(parsed.clone_url, "https://github.com/mattpocock/skills");
        assert_eq!(parsed.branch.as_deref(), Some("main"));
        assert_eq!(
            parsed.sub_path.as_deref(),
            Some("skills/productivity/grill-me")
        );
    }

    #[test]
    fn github_tree_url_keeps_the_directory_path() {
        let parsed = parse_source_url("https://github.com/user/repo/tree/dev/skills/foo");
        assert_eq!(parsed.clone_url, "https://github.com/user/repo");
        assert_eq!(parsed.branch.as_deref(), Some("dev"));
        assert_eq!(parsed.sub_path.as_deref(), Some("skills/foo"));
    }

    #[test]
    fn github_tree_url_without_a_path_means_repo_root() {
        let parsed = parse_source_url("https://github.com/user/repo/tree/main");
        assert_eq!(parsed.clone_url, "https://github.com/user/repo");
        assert_eq!(parsed.branch.as_deref(), Some("main"));
        assert_eq!(parsed.sub_path, None);
    }

    #[test]
    fn gitlab_dash_blob_url_is_recognized() {
        let parsed =
            parse_source_url("https://gitlab.com/user/repo/-/blob/main/skills/foo/SKILL.md");
        assert_eq!(parsed.clone_url, "https://gitlab.com/user/repo");
        assert_eq!(parsed.branch.as_deref(), Some("main"));
        assert_eq!(parsed.sub_path.as_deref(), Some("skills/foo"));
    }

    #[test]
    fn plain_clone_urls_pass_through_unchanged() {
        for url in [
            "https://github.com/user/repo",
            "https://github.com/user/repo.git",
            "git@github.com:user/repo.git",
            "/local/path/repo",
        ] {
            let parsed = parse_source_url(url);
            assert_eq!(parsed.clone_url, url);
            assert_eq!(parsed.sub_path, None);
            assert_eq!(parsed.branch, None);
        }
    }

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
