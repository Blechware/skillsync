//! Symlink management between the Claude skills directory and the repo.
//!
//! A "managed" entry in `~/.claude/skills/` is a symlink whose destination
//! is inside the repo's `skills/` directory. Everything else (real
//! directories, regular files, symlinks pointing elsewhere) is "unmanaged"
//! and skillsync never touches it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// What lives at a given path inside the Claude skills directory.
#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    /// Nothing there.
    Missing,
    /// A symlink into the repo's `skills/` directory.
    Managed {
        /// Where the symlink points.
        dest: PathBuf,
        /// True when the destination no longer exists (skill was deleted).
        broken: bool,
    },
    /// A real directory, regular file, or symlink pointing outside the repo.
    Unmanaged,
}

/// Classify the entry at `link_path` relative to the repo's skills dir.
pub fn classify(link_path: &Path, repo_skills_dir: &Path) -> Result<Entry> {
    let meta = match std::fs::symlink_metadata(link_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Entry::Missing),
        Err(err) => {
            return Err(err).with_context(|| format!("could not inspect {}", link_path.display()))
        }
    };
    if !meta.file_type().is_symlink() {
        return Ok(Entry::Unmanaged);
    }
    let dest = std::fs::read_link(link_path)
        .with_context(|| format!("could not read symlink {}", link_path.display()))?;
    if dest.starts_with(repo_skills_dir) {
        let broken = !dest.exists();
        Ok(Entry::Managed { dest, broken })
    } else {
        Ok(Entry::Unmanaged)
    }
}

/// Create the symlink `skills_dir/<name>` -> `repo_skills_dir/<name>`.
pub fn create_link(skills_dir: &Path, repo_skills_dir: &Path, name: &str) -> Result<()> {
    std::fs::create_dir_all(skills_dir)
        .with_context(|| format!("could not create {}", skills_dir.display()))?;
    let link = skills_dir.join(name);
    let target = repo_skills_dir.join(name);
    std::os::unix::fs::symlink(&target, &link).with_context(|| {
        format!(
            "could not create symlink {} -> {}",
            link.display(),
            target.display()
        )
    })?;
    Ok(())
}

/// Outcome of [`reconcile`], used to print the sync summary.
#[derive(Debug, Default)]
pub struct SyncReport {
    pub linked: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
    pub unmanaged: Vec<String>,
    pub warnings: Vec<String>,
}

/// Bring the Claude skills directory in line with the auto-link set:
///
/// - create missing symlinks for every skill in `auto_link`
/// - remove managed symlinks whose target skill no longer exists
/// - leave everything unmanaged alone, but report it
///
/// Managed symlinks to skills outside the auto-link set (opt-in skills
/// linked with `skillsync link`) are kept as long as their target exists.
pub fn reconcile(
    repo_skills_dir: &Path,
    skills_dir: &Path,
    auto_link: &BTreeSet<String>,
) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    std::fs::create_dir_all(skills_dir)
        .with_context(|| format!("could not create {}", skills_dir.display()))?;

    let mut handled: BTreeSet<String> = BTreeSet::new();

    for name in auto_link {
        handled.insert(name.clone());
        let target = repo_skills_dir.join(name);
        if !target.is_dir() {
            report.warnings.push(format!(
                "skill '{name}' is in the auto-link set but {} does not exist; remove it from manifest.yaml or restore the directory",
                target.display()
            ));
            continue;
        }
        match classify(&skills_dir.join(name), repo_skills_dir)? {
            Entry::Missing => {
                create_link(skills_dir, repo_skills_dir, name)?;
                report.linked.push(name.clone());
            }
            Entry::Managed { dest, .. } if dest == target => {
                report.unchanged.push(name.clone());
            }
            Entry::Managed { .. } => {
                // Points into the repo but at the wrong place (e.g. a stale
                // absolute path after the repo moved). Re-point it.
                std::fs::remove_file(skills_dir.join(name))?;
                create_link(skills_dir, repo_skills_dir, name)?;
                report.linked.push(name.clone());
            }
            Entry::Unmanaged => {
                report.unmanaged.push(name.clone());
                report.warnings.push(format!(
                    "cannot link '{name}': {} already exists and is not managed by skillsync",
                    skills_dir.join(name).display()
                ));
            }
        }
    }

    // Sweep the rest of the directory for broken managed links and
    // unmanaged entries.
    let mut names: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(skills_dir)
        .with_context(|| format!("could not read {}", skills_dir.display()))?
    {
        if let Some(name) = entry?.file_name().to_str() {
            names.push(name.to_string());
        }
    }
    names.sort();

    for name in names {
        if handled.contains(&name) {
            continue;
        }
        match classify(&skills_dir.join(name.as_str()), repo_skills_dir)? {
            Entry::Managed { broken: true, .. } => {
                std::fs::remove_file(skills_dir.join(name.as_str()))?;
                report.removed.push(name);
            }
            Entry::Managed { broken: false, .. } => {
                // An opt-in skill linked by hand; keep it.
                report.unchanged.push(name);
            }
            Entry::Unmanaged => report.unmanaged.push(name),
            Entry::Missing => {}
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let repo_skills = tmp.path().join("repo").join("skills");
        let skills_dir = tmp.path().join("claude-skills");
        std::fs::create_dir_all(&repo_skills).unwrap();
        std::fs::create_dir_all(&skills_dir).unwrap();
        (tmp, repo_skills, skills_dir)
    }

    #[test]
    fn missing_entry_is_classified_missing() {
        let (_tmp, repo_skills, skills_dir) = setup();
        let entry = classify(&skills_dir.join("nope"), &repo_skills).unwrap();
        assert_eq!(entry, Entry::Missing);
    }

    #[test]
    fn real_directory_is_unmanaged() {
        let (_tmp, repo_skills, skills_dir) = setup();
        std::fs::create_dir(skills_dir.join("mine")).unwrap();
        let entry = classify(&skills_dir.join("mine"), &repo_skills).unwrap();
        assert_eq!(entry, Entry::Unmanaged);
    }

    #[test]
    fn symlink_pointing_elsewhere_is_unmanaged() {
        let (tmp, repo_skills, skills_dir) = setup();
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, skills_dir.join("foreign")).unwrap();
        let entry = classify(&skills_dir.join("foreign"), &repo_skills).unwrap();
        assert_eq!(entry, Entry::Unmanaged);
    }

    #[test]
    fn symlink_into_repo_is_managed_and_broken_when_target_is_gone() {
        let (_tmp, repo_skills, skills_dir) = setup();
        std::fs::create_dir(repo_skills.join("alive")).unwrap();
        create_link(&skills_dir, &repo_skills, "alive").unwrap();
        create_link(&skills_dir, &repo_skills, "dead").unwrap();

        match classify(&skills_dir.join("alive"), &repo_skills).unwrap() {
            Entry::Managed { broken, .. } => assert!(!broken),
            other => panic!("expected managed link, got {other:?}"),
        }
        match classify(&skills_dir.join("dead"), &repo_skills).unwrap() {
            Entry::Managed { broken, .. } => assert!(broken),
            other => panic!("expected managed link, got {other:?}"),
        }
    }
}
