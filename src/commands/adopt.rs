//! `skillsync adopt <path> [--register]` - move an existing skill directory
//! into the repo and leave a symlink behind.

use std::path::Path;

use anyhow::{Context, Result};

use crate::config::Settings;
use crate::manifest::{validate_skill_name, Manifest, SkillEntry};
use crate::user_bail;

pub fn run(settings: &Settings, path: &Path, register: bool) -> Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => user_bail!("{} does not exist.", path.display()),
    };
    if meta.file_type().is_symlink() {
        user_bail!(
            "{} is a symlink, not a real directory - it may already be managed by skillsync.",
            path.display()
        );
    }
    if !meta.is_dir() {
        user_bail!("{} is not a directory.", path.display());
    }

    let source = path
        .canonicalize()
        .with_context(|| format!("could not resolve {}", path.display()))?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.to_string())
        .unwrap_or_default();
    validate_skill_name(&name)?;

    if source.starts_with(&settings.repo_path) {
        user_bail!(
            "{} is already inside the skills repo; nothing to adopt.",
            source.display()
        );
    }

    let dest = settings.repo_skills_dir().join(&name);
    if dest.exists() {
        user_bail!(
            "a skill named '{name}' already exists in the repo at {}.\nRename one of them first.",
            dest.display()
        );
    }

    std::fs::create_dir_all(settings.repo_skills_dir())?;
    move_dir(&source, &dest)?;
    std::os::unix::fs::symlink(&dest, &source).with_context(|| {
        format!(
            "moved the skill into the repo but could not create the symlink {} -> {}",
            source.display(),
            dest.display()
        )
    })?;
    println!(
        "Moved {} into the repo and left a symlink behind.",
        source.display()
    );

    if register {
        let manifest_path = settings.manifest_path();
        let mut manifest = Manifest::load(&manifest_path)?;
        manifest
            .skills
            .insert(name.clone(), SkillEntry { auto_link: true });
        manifest.save(&manifest_path)?;
        println!("Registered '{name}' in the manifest with auto_link: true.");
    } else {
        println!(
            "Not registered in the manifest; other machines will not see it until you add it (or re-run with --register)."
        );
    }
    println!("Run `skillsync push` to share it.");
    Ok(())
}

/// Move a directory, falling back to copy + delete when source and
/// destination are on different filesystems.
fn move_dir(source: &Path, dest: &Path) -> Result<()> {
    match std::fs::rename(source, dest) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_dir_recursive(source, dest)?;
            std::fs::remove_dir_all(source)
                .with_context(|| format!("could not remove {}", source.display()))?;
            Ok(())
        }
    }
}

fn copy_dir_recursive(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("could not copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}
