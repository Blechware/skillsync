//! Project-level skill links: `skillsync link <skill> --project [path]`.
//!
//! Links a shared skill into a project's `.claude/skills/` instead of the
//! global `~/.claude/skills/`. Because the symlink contains a
//! machine-specific absolute path, the link itself must never be committed
//! to the project's repository - so linking also appends the link path to
//! the project's `.gitignore`, idempotently. The skill content stays in
//! the shared skills repo, as always.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::Settings;
use crate::linker::{classify, create_link, Entry};
use crate::user_bail;

pub fn link(settings: &Settings, skill: &str, project: &Path) -> Result<()> {
    let repo_skills = settings.repo_skills_dir();
    if !repo_skills.join(skill).is_dir() {
        user_bail!(
            "no skill named '{skill}' in the repo ({}).\nRun `skillsync list` to see available skills.",
            repo_skills.display()
        );
    }

    let root = project_root(project)?;
    let project_skills = root.join(".claude").join("skills");
    let link_path = project_skills.join(skill);

    match classify(&link_path, &repo_skills)? {
        Entry::Missing => {
            create_link(&project_skills, &repo_skills, skill)?;
            println!(
                "Linked {} -> {}",
                link_path.display(),
                repo_skills.join(skill).display()
            );
        }
        Entry::Managed { broken: false, .. } => {
            println!("'{skill}' is already linked in this project.");
        }
        Entry::Managed { broken: true, .. } => {
            std::fs::remove_file(&link_path)?;
            create_link(&project_skills, &repo_skills, skill)?;
            println!(
                "Re-linked {} (the old link was broken).",
                link_path.display()
            );
        }
        Entry::Unmanaged => {
            user_bail!(
                "{} already exists and is not managed by skillsync (a real directory/file or a symlink pointing elsewhere).\nMove it aside first.",
                link_path.display()
            );
        }
    }

    let entry = gitignore_entry(skill);
    if gitignore_add(&root, &entry)? {
        println!("Added '{entry}' to {}", root.join(".gitignore").display());
    }
    Ok(())
}

pub fn unlink(settings: &Settings, skill: &str, project: &Path) -> Result<()> {
    let root = project_root(project)?;
    let link_path = root.join(".claude").join("skills").join(skill);

    match classify(&link_path, &settings.repo_skills_dir())? {
        Entry::Managed { .. } => {
            std::fs::remove_file(&link_path)?;
            println!("Unlinked '{skill}' from {}.", root.display());
        }
        Entry::Missing => {
            println!("'{skill}' is not linked in this project; nothing to do.");
        }
        Entry::Unmanaged => {
            user_bail!(
                "{} is not managed by skillsync (a real directory/file or a symlink pointing elsewhere); refusing to remove it.",
                link_path.display()
            );
        }
    }

    let entry = gitignore_entry(skill);
    if gitignore_remove(&root, &entry)? {
        println!(
            "Removed '{entry}' from {}",
            root.join(".gitignore").display()
        );
    }
    Ok(())
}

fn gitignore_entry(skill: &str) -> String {
    format!(".claude/skills/{skill}")
}

/// The project root: walk up from `start` to the nearest directory that
/// contains `.git`. When no `.git` is found (not a git project), `start`
/// itself is the root.
fn project_root(start: &Path) -> Result<PathBuf> {
    let start = start.canonicalize().map_err(|_| {
        crate::errors::UserError(format!("project path {} does not exist.", start.display()))
    })?;
    let mut dir = start.as_path();
    loop {
        if dir.join(".git").exists() {
            return Ok(dir.to_path_buf());
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => return Ok(start.clone()),
        }
    }
}

/// Append `entry` to `<root>/.gitignore` unless an identical line is
/// already there. Returns true when the file was changed. Creates the
/// file when missing and never rewrites existing lines.
fn gitignore_add(root: &Path, entry: &str) -> Result<bool> {
    let path = root.join(".gitignore");
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err).with_context(|| format!("could not read {}", path.display())),
    };
    if existing.lines().any(|line| line.trim() == entry) {
        return Ok(false);
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(entry);
    updated.push('\n');
    std::fs::write(&path, updated)
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(true)
}

/// Remove the line matching `entry` from `<root>/.gitignore`, leaving all
/// other lines untouched. Returns true when the file was changed.
fn gitignore_remove(root: &Path, entry: &str) -> Result<bool> {
    let path = root.join(".gitignore");
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return Ok(false),
    };
    if !existing.lines().any(|line| line.trim() == entry) {
        return Ok(false);
    }
    let kept: Vec<&str> = existing
        .lines()
        .filter(|line| line.trim() != entry)
        .collect();
    let mut updated = kept.join("\n");
    if !updated.is_empty() {
        updated.push('\n');
    }
    std::fs::write(&path, updated)
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitignore_is_created_with_the_entry_when_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(gitignore_add(tmp.path(), ".claude/skills/foo").unwrap());
        let text = std::fs::read_to_string(tmp.path().join(".gitignore")).unwrap();
        assert_eq!(text, ".claude/skills/foo\n");
    }

    #[test]
    fn gitignore_add_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(gitignore_add(tmp.path(), ".claude/skills/foo").unwrap());
        assert!(!gitignore_add(tmp.path(), ".claude/skills/foo").unwrap());
        let text = std::fs::read_to_string(tmp.path().join(".gitignore")).unwrap();
        assert_eq!(
            text.matches(".claude/skills/foo").count(),
            1,
            "entry must not be duplicated: {text}"
        );
    }

    #[test]
    fn gitignore_add_preserves_existing_lines_and_missing_final_newline() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".gitignore"), "node_modules\n/dist").unwrap();
        gitignore_add(tmp.path(), ".claude/skills/foo").unwrap();
        let text = std::fs::read_to_string(tmp.path().join(".gitignore")).unwrap();
        assert_eq!(text, "node_modules\n/dist\n.claude/skills/foo\n");
    }

    #[test]
    fn gitignore_remove_takes_out_only_the_matching_line() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join(".gitignore"),
            "node_modules\n.claude/skills/foo\n/dist\n",
        )
        .unwrap();
        assert!(gitignore_remove(tmp.path(), ".claude/skills/foo").unwrap());
        let text = std::fs::read_to_string(tmp.path().join(".gitignore")).unwrap();
        assert_eq!(text, "node_modules\n/dist\n");
        // Removing again changes nothing.
        assert!(!gitignore_remove(tmp.path(), ".claude/skills/foo").unwrap());
    }

    #[test]
    fn project_root_walks_up_to_the_directory_containing_dot_git() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("myproject");
        let nested = root.join("src").join("deep");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        assert_eq!(project_root(&nested).unwrap(), root.canonicalize().unwrap());
    }

    #[test]
    fn project_root_falls_back_to_the_given_path_without_dot_git() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plain");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(project_root(&dir).unwrap(), dir.canonicalize().unwrap());
    }

    #[test]
    fn project_root_rejects_missing_paths() {
        let err = project_root(Path::new("/no/such/place")).unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }
}
