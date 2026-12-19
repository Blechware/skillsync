//! One module per subcommand. Each exposes a `run` function (or `link` /
//! `unlink` for the link module) that takes resolved [`crate::config::Settings`].

pub mod add;
pub mod adopt;
pub mod import;
pub mod init;
pub mod link;
pub mod list;
pub mod push;
pub mod status;
pub mod sync;
pub mod update;

use crate::config::Settings;
use crate::linker::{classify, Entry};
use crate::manifest::Manifest;
use std::path::Path;

/// Human-readable link state for one target.
pub fn link_state(entry: Entry) -> &'static str {
    match entry {
        Entry::Missing => "not linked",
        Entry::Managed { broken: false, .. } => "linked",
        Entry::Managed { broken: true, .. } => "linked (broken)",
        Entry::Unmanaged => "blocked (unmanaged entry in the way)",
    }
}

/// Per-target link state for a skill, e.g. `claude:linked opencode:not linked`.
pub fn target_states(
    settings: &Settings,
    repo_skills: &Path,
    skill: &str,
) -> anyhow::Result<String> {
    let mut parts = Vec::new();
    for target in &settings.targets {
        let entry = classify(&target.skills_dir.join(skill), repo_skills)?;
        parts.push(format!("{}:{}", target.harness.name(), link_state(entry)));
    }
    if parts.is_empty() {
        Ok("(no targets enabled)".to_string())
    } else {
        Ok(parts.join(" "))
    }
}

/// Print the standard warning for skill directories that exist in the repo
/// but are not registered in the manifest.
pub fn warn_unregistered(manifest: &Manifest, repo_skills_dir: &Path) -> anyhow::Result<()> {
    for name in manifest.unregistered_skills(repo_skills_dir)? {
        println!(
            "warning: skill '{name}' exists in the repo but is not in manifest.yaml (treated as auto_link: false).\n         Register it with `skillsync adopt --register` semantics by editing manifest.yaml, e.g.:\n           {name}:\n             auto_link: true"
        );
    }
    Ok(())
}

/// Print a [`crate::linker::SyncReport`] in the standard summary format,
/// labeled with the target harness it belongs to.
pub fn print_report(report: &crate::linker::SyncReport, target: &str) {
    println!("{target}:");
    for warning in &report.warnings {
        println!("warning: {target}: {warning}");
    }
    let join = |names: &[String]| {
        if names.is_empty() {
            "-".to_string()
        } else {
            names.join(", ")
        }
    };
    println!("linked:    {}", join(&report.linked));
    println!("removed:   {}", join(&report.removed));
    println!("unchanged: {}", join(&report.unchanged));
    println!("unmanaged: {}", join(&report.unmanaged));
}
