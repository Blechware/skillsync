//! `skillsync sync` - pull the repo, then reconcile symlinks.

use anyhow::Result;

use crate::config::Settings;
use crate::git::GitRepo;
use crate::manifest::Manifest;
use crate::user_bail;

pub fn run(settings: &Settings) -> Result<()> {
    let repo = GitRepo::new(&settings.repo_path);

    // Never pull over local edits: that risks merge conflicts inside skill
    // files. The user decides first - push or discard.
    let dirty = repo.status_lines(&["skills", "manifest.yaml"])?;
    if !dirty.is_empty() {
        user_bail!(
            "the skills repo at {} has uncommitted changes:\n  {}\nRun `skillsync push` to publish them, or discard them with `git -C {} checkout -- .` / `git -C {} clean -fd skills`, then sync again.",
            settings.repo_path.display(),
            dirty.join("\n  "),
            settings.repo_path.display(),
            settings.repo_path.display()
        );
    }

    if repo.has_upstream()? {
        let pull = repo.pull_ff_only()?;
        if !pull.success {
            user_bail!(
                "`git pull --ff-only` failed in {}:\n  {}\nThe local and remote histories have probably diverged. Resolve it in the repo (e.g. `git -C {} pull --rebase`), then run `skillsync sync` again.",
                settings.repo_path.display(),
                pull.stderr.trim().replace('\n', "\n  "),
                settings.repo_path.display()
            );
        }
        let summary = pull.stdout.lines().next().unwrap_or("").trim().to_string();
        if summary != "Already up to date." && !summary.is_empty() {
            println!("Pulled: {summary}");
        }
    } else {
        println!("note: no upstream branch configured; skipping pull.");
    }

    let manifest = Manifest::load(&settings.manifest_path())?;
    super::warn_unregistered(&manifest, &settings.repo_skills_dir())?;
    let auto = manifest.effective_auto_link(settings.profile.as_deref())?;
    if let Some(profile) = &settings.profile {
        println!("profile:   {profile}");
    }
    for target in &settings.targets {
        let report =
            crate::linker::reconcile(&settings.repo_skills_dir(), &target.skills_dir, &auto)?;
        super::print_report(&report, target.harness.name());
    }
    Ok(())
}
