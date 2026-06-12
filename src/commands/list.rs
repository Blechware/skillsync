//! `skillsync list` - every skill in the repo, with link state and the
//! first line of its description.

use std::path::Path;

use anyhow::Result;

use crate::config::Settings;
use crate::linker::{classify, Entry};
use crate::manifest::{list_skill_dirs, Manifest};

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

/// First line of the `description:` field in the SKILL.md frontmatter.
fn skill_description(skill_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(skill_dir.join("SKILL.md")).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("description:") {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::skill_description;

    fn write_skill(dir: &std::path::Path, skill_md: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), skill_md).unwrap();
    }

    #[test]
    fn description_is_read_from_frontmatter() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(
            &dir,
            "---\nname: s\ndescription: Does the thing\n---\n\n# s\n",
        );
        assert_eq!(skill_description(&dir).unwrap(), "Does the thing");
    }

    #[test]
    fn missing_frontmatter_yields_no_description() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(&dir, "# just markdown\n");
        assert_eq!(skill_description(&dir), None);
    }

    #[test]
    fn missing_skill_md_yields_no_description() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(skill_description(&dir), None);
    }
}
