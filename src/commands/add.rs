//! `skillsync add <name> [--no-auto-link]` - scaffold a new skill.

use anyhow::Result;

use crate::config::Settings;
use crate::manifest::{validate_skill_name, Manifest, SkillEntry};
use crate::user_bail;

pub fn run(settings: &Settings, name: &str, auto_link: bool) -> Result<()> {
    validate_skill_name(name)?;

    let skill_dir = settings.repo_skills_dir().join(name);
    if skill_dir.exists() {
        user_bail!(
            "skill '{name}' already exists at {}.\nPick another name, or edit the existing skill.",
            skill_dir.display()
        );
    }

    std::fs::create_dir_all(&skill_dir)?;
    std::fs::write(
        skill_dir.join("SKILL.md"),
        format!(
            "---\nname: {name}\ndescription: TODO - one line describing when the agent should use this skill\n---\n\n# {name}\n\nTODO: write the skill instructions here.\n"
        ),
    )?;

    let manifest_path = settings.manifest_path();
    let mut manifest = Manifest::load(&manifest_path)?;
    manifest.skills.insert(
        name.to_string(),
        SkillEntry {
            auto_link,
            ..Default::default()
        },
    );
    manifest.save(&manifest_path)?;

    crate::commands::link::link(settings, name, &[])?;

    println!(
        "Created {} and registered it in the manifest (auto_link: {auto_link}).",
        skill_dir.join("SKILL.md").display()
    );
    println!("Edit the SKILL.md, then run `skillsync push` to share it with your other machines.");
    Ok(())
}
