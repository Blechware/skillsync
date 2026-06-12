//! `skillsync list` - every skill in the repo, with link state and the
//! first line of its description.

use anyhow::Result;

use crate::config::Settings;
use crate::linker::{classify, Entry};
use crate::manifest::{list_skill_dirs, Manifest};
use crate::skillmd::skill_description;

pub fn run(settings: &Settings) -> Result<()> {
    let manifest = Manifest::load(&settings.manifest_path())?;
    let repo_skills = settings.repo_skills_dir();
    super::warn_unregistered(&manifest, &repo_skills)?;

    let names = list_skill_dirs(&repo_skills)?;
    if names.is_empty() {
        println!("No skills in the repo yet. Create one with `skillsync add <name>`.");
        return Ok(());
    }

    for name in names {
        let auto = manifest
            .skills
            .get(&name)
            .map(|entry| if entry.auto_link { "auto" } else { "opt-in" })
            .unwrap_or("unregistered");
        let linked = match classify(&settings.skills_dir.join(&name), &repo_skills)? {
            Entry::Managed { broken: false, .. } => "linked",
            _ => "not linked",
        };
        let description = skill_description(&repo_skills.join(&name))
            .unwrap_or_else(|| "(no description)".into());
        println!("{name:<30} {auto:<12} {linked:<11} {description}");
    }
    Ok(())
}
