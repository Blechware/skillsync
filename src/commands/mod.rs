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

use crate::manifest::Manifest;
use std::path::Path;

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

/// Print a [`crate::linker::SyncReport`] in the standard summary format.
pub fn print_report(report: &crate::linker::SyncReport) {
    for warning in &report.warnings {
        println!("warning: {warning}");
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
