//! `skillsync status` - repo, git, and link state at a glance.

use anyhow::Result;

use crate::config::Settings;
use crate::git::GitRepo;
use crate::linker::{classify, Entry};
use crate::manifest::{list_skill_dirs, Manifest};

pub fn run(settings: &Settings) -> Result<()> {
    let repo = GitRepo::new(&settings.repo_path);

    println!("repo:      {}", settings.repo_path.display());
    println!("targets:");
    for target in &settings.targets {
        println!(
            "  {}: {}",
            target.harness.name(),
            target.skills_dir.display()
        );
    }
    println!(
        "profile:   {}",
        settings.profile.as_deref().unwrap_or("(none)")
    );

    // Git state. Fetch so ahead/behind counts are current, but stay usable
    // offline: a failed fetch only makes the counts stale.
    if !repo.fetch()?.success {
        println!("git:       (could not reach remote; ahead/behind may be stale)");
    }
    let dirty = repo.status_lines(&["skills", "manifest.yaml"])?;
    if dirty.is_empty() {
        println!("git:       clean");
    } else {
        println!("git:       dirty - run `skillsync push` to publish:");
        for line in &dirty {
            println!("             {line}");
        }
    }
    match repo.behind_ahead()? {
        Some((behind, ahead)) => {
            println!("git:       ahead {ahead}, behind {behind} (vs origin)");
            if behind > 0 {
                println!("           run `skillsync sync` to pull.");
            }
        }
        None => println!("git:       no upstream branch"),
    }

    // Link table.
    let manifest = Manifest::load(&settings.manifest_path())?;
    super::warn_unregistered(&manifest, &settings.repo_skills_dir())?;
    let repo_skills = settings.repo_skills_dir();
    println!("\nskills:");
    for name in list_skill_dirs(&repo_skills)? {
        let auto = manifest
            .skills
            .get(&name)
            .map(|entry| if entry.auto_link { "auto" } else { "opt-in" })
            .unwrap_or("unregistered");
        let states = super::target_states(settings, &repo_skills, &name)?;
        println!("  {name:<30} {auto:<12} {states}");
    }

    // Anything in each target skills dir that we do not manage.
    for target in &settings.targets {
        let mut unmanaged = Vec::new();
        if target.skills_dir.is_dir() {
            for entry in std::fs::read_dir(&target.skills_dir)? {
                let entry = entry?;
                if classify(&entry.path(), &repo_skills)? == Entry::Unmanaged {
                    if let Some(name) = entry.file_name().to_str() {
                        unmanaged.push(name.to_string());
                    }
                }
            }
        }
        unmanaged.sort();
        if !unmanaged.is_empty() {
            println!(
                "\nunmanaged entries in {} ({}, left alone):",
                target.skills_dir.display(),
                target.harness.name()
            );
            for name in unmanaged {
                println!("  {name}");
            }
        }
    }
    Ok(())
}
