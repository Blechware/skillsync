//! `skillsync link <skill>` and `skillsync unlink <skill>`.

use anyhow::Result;

use crate::config::Settings;
use crate::linker::{classify, create_link, Entry};
use crate::user_bail;

pub fn link(settings: &Settings, skill: &str, requested_targets: &[String]) -> Result<()> {
    let repo_skills = settings.repo_skills_dir();
    if !repo_skills.join(skill).is_dir() {
        user_bail!(
            "no skill named '{skill}' in the repo ({}).\nRun `skillsync list` to see available skills.",
            repo_skills.display()
        );
    }

    let targets = settings.selected_targets(requested_targets)?;

    // Preflight every selected target before changing anything, so a blocked
    // target never leaves a half-linked set behind.
    let mut planned = Vec::new();
    for target in targets {
        let link_path = target.skills_dir.join(skill);
        let entry = classify(&link_path, &repo_skills)?;
        if entry == Entry::Unmanaged {
            user_bail!(
                "target '{}': {} already exists and is not managed by skillsync (a real directory/file or a symlink pointing elsewhere).\nMove it aside first, or adopt a real skill directory with `skillsync adopt {} --register`.",
                target.harness.name(),
                link_path.display(),
                link_path.display()
            );
        }
        planned.push((target, entry));
    }

    for (target, entry) in planned {
        let link_path = target.skills_dir.join(skill);
        match entry {
            Entry::Missing => {
                create_link(&target.skills_dir, &repo_skills, skill)?;
                println!(
                    "Linked {} -> {} ({})",
                    link_path.display(),
                    repo_skills.join(skill).display(),
                    target.harness.name()
                );
            }
            Entry::Managed { broken: false, .. } => {
                println!("'{skill}' is already linked in {}.", target.harness.name());
            }
            Entry::Managed { broken: true, .. } => {
                // Stale link from an earlier repo location; re-point it.
                std::fs::remove_file(&link_path)?;
                create_link(&target.skills_dir, &repo_skills, skill)?;
                println!(
                    "Re-linked {} (the old link was broken).",
                    link_path.display()
                );
            }
            Entry::Unmanaged => {}
        }
    }
    Ok(())
}

pub fn unlink(settings: &Settings, skill: &str, requested_targets: &[String]) -> Result<()> {
    let repo_skills = settings.repo_skills_dir();
    let targets = settings.selected_targets(requested_targets)?;

    let mut planned = Vec::new();
    for target in targets {
        let link_path = target.skills_dir.join(skill);
        let entry = classify(&link_path, &repo_skills)?;
        if entry == Entry::Unmanaged {
            user_bail!(
                "target '{}': {} is not managed by skillsync (a real directory/file or a symlink pointing elsewhere); refusing to remove it.\nMove it aside first if you no longer need it.",
                target.harness.name(),
                link_path.display()
            );
        }
        planned.push((target, entry));
    }

    for (target, entry) in planned {
        match entry {
            Entry::Managed { .. } => {
                std::fs::remove_file(target.skills_dir.join(skill))?;
                println!(
                    "Unlinked '{skill}' from {}. The skill itself is still in the repo; relink it any time with `skillsync link {skill}`.",
                    target.harness.name()
                );
            }
            Entry::Missing => {
                println!(
                    "'{skill}' is not linked in {}; nothing to do.",
                    target.harness.name()
                );
            }
            Entry::Unmanaged => {}
        }
    }
    Ok(())
}
