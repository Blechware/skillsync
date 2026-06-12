//! `skillsync link <skill>` and `skillsync unlink <skill>`.

use anyhow::Result;

use crate::config::Settings;
use crate::linker::{classify, create_link, Entry};
use crate::user_bail;

pub fn link(settings: &Settings, skill: &str) -> Result<()> {
    let repo_skills = settings.repo_skills_dir();
    if !repo_skills.join(skill).is_dir() {
        user_bail!(
            "no skill named '{skill}' in the repo ({}).\nRun `skillsync list` to see available skills.",
            repo_skills.display()
        );
    }

    let link_path = settings.skills_dir.join(skill);
    match classify(&link_path, &repo_skills)? {
        Entry::Missing => {
            create_link(&settings.skills_dir, &repo_skills, skill)?;
            println!(
                "Linked {} -> {}",
                link_path.display(),
                repo_skills.join(skill).display()
            );
        }
        Entry::Managed { broken: false, .. } => {
            println!("'{skill}' is already linked.");
        }
        Entry::Managed { broken: true, .. } => {
            // Stale link from an earlier repo location; re-point it.
            std::fs::remove_file(&link_path)?;
            create_link(&settings.skills_dir, &repo_skills, skill)?;
            println!(
                "Re-linked {} (the old link was broken).",
                link_path.display()
            );
        }
        Entry::Unmanaged => {
            user_bail!(
                "{} already exists and is not managed by skillsync (a real directory/file or a symlink pointing elsewhere).\nMove it aside first, or adopt it with `skillsync adopt {}`.",
                link_path.display(),
                link_path.display()
            );
        }
    }
    Ok(())
}

pub fn unlink(settings: &Settings, skill: &str) -> Result<()> {
    let link_path = settings.skills_dir.join(skill);
    match classify(&link_path, &settings.repo_skills_dir())? {
        Entry::Managed { .. } => {
            std::fs::remove_file(&link_path)?;
            println!(
                "Unlinked '{skill}'. The skill itself is still in the repo; relink it any time with `skillsync link {skill}`."
            );
        }
        Entry::Missing => {
            println!("'{skill}' is not linked; nothing to do.");
        }
        Entry::Unmanaged => {
            user_bail!(
                "{} is not managed by skillsync (a real directory/file or a symlink pointing elsewhere); refusing to remove it.",
                link_path.display()
            );
        }
    }
    Ok(())
}
