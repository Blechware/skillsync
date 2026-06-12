//! `skillsync update <skill>` - re-fetch an imported skill from the source
//! URL recorded in the manifest, replacing the vendored copy.

use anyhow::{Context, Result};

use crate::config::Settings;
use crate::git::{self, GitRepo};
use crate::manifest::Manifest;
use crate::user_bail;

pub fn run(settings: &Settings, skill: &str) -> Result<()> {
    let manifest = Manifest::load(&settings.manifest_path())?;
    let Some(entry) = manifest.skills.get(skill) else {
        user_bail!(
            "'{skill}' is not in manifest.yaml.\nRun `skillsync list` to see the skills in the repo."
        );
    };
    let Some(source) = entry.source.clone() else {
        user_bail!(
            "skill '{skill}' was not imported from a URL (it has no `source` in manifest.yaml).\nEdit the skill directly and `skillsync push`, or add a `source:` to its manifest entry."
        );
    };
    let sub_path = entry.source_path.clone();
    let branch = entry.source_ref.clone();

    // Never overwrite local edits silently - same protection as `sync`.
    let repo = GitRepo::new(&settings.repo_path);
    let pathspec = format!("skills/{skill}");
    let dirty = repo.status_lines(&[&pathspec])?;
    if !dirty.is_empty() {
        user_bail!(
            "skill '{skill}' has uncommitted local changes:\n  {}\nRun `skillsync push` to keep them (then update), or discard them first.",
            dirty.join("\n  ")
        );
    }

    let tmp = tempfile::tempdir().context("could not create a temporary directory")?;
    let clone_dir = tmp.path().join("update");
    println!("Fetching {source} ...");
    let clone = git::clone_shallow(&source, &clone_dir, branch.as_deref())?;
    if !clone.success {
        user_bail!(
            "could not clone {source}:\n  {}\nCheck that the source still exists, or fix the `source` of '{skill}' in manifest.yaml.",
            clone.stderr.trim().replace('\n', "\n  ")
        );
    }

    let source_dir = super::import::source_dir_in_clone(&clone_dir, sub_path.as_deref());
    if !source_dir.join("SKILL.md").is_file() {
        user_bail!(
            "the upstream repo no longer contains a SKILL.md at {}.\nFix the `source` / `source_path` of '{skill}' in manifest.yaml.",
            sub_path.as_deref().unwrap_or("the repo root")
        );
    }

    let dest = settings.repo_skills_dir().join(skill);
    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .with_context(|| format!("could not remove {}", dest.display()))?;
    }
    crate::fsutil::copy_dir_recursive(&source_dir, &dest, &[".git"])?;

    let changed = repo.status_lines(&[&pathspec])?;
    if changed.is_empty() {
        println!("'{skill}' is already up to date with {source}.");
    } else {
        println!("Updated '{skill}' from {source}:");
        for line in &changed {
            println!("  {line}");
        }
        println!("Run `skillsync push` to share the update.");
    }
    Ok(())
}
