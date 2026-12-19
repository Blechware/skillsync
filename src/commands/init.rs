//! `skillsync init <git-url> [--path <dir>] [--profile <name>] [--target <name>]...`

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::config::{self, Settings};
use crate::git::GitRepo;
use crate::manifest::Manifest;
use crate::user_bail;

#[allow(clippy::too_many_arguments)]
pub fn run(
    git_url: &str,
    path_flag: Option<PathBuf>,
    repo_flag: Option<PathBuf>,
    skills_dir_flag: Option<PathBuf>,
    opencode_skills_dir_flag: Option<PathBuf>,
    profile: Option<String>,
    target_names: &[String],
) -> Result<()> {
    let resolved = config::resolve_init(
        path_flag,
        repo_flag,
        skills_dir_flag,
        opencode_skills_dir_flag,
        profile,
        target_names,
    )?;
    let repo_path = resolved.repo_path;

    let repo = if repo_path.exists() {
        let existing = GitRepo::new(&repo_path);
        if !existing.is_repo() {
            user_bail!(
                "{} already exists but is not a git repository.\nMove it aside or pass a different location with --path.",
                repo_path.display()
            );
        }
        match existing.origin_url() {
            Some(url) if url == git_url => {
                println!(
                    "{} is already a clone of {git_url}; reusing it.",
                    repo_path.display()
                );
                existing
            }
            Some(url) => user_bail!(
                "{} is a git repository, but its origin is {url}, not {git_url}.\nMove it aside or pass a different location with --path.",
                repo_path.display()
            ),
            None => user_bail!(
                "{} is a git repository but has no 'origin' remote.\nMove it aside or pass a different location with --path.",
                repo_path.display()
            ),
        }
    } else {
        println!("Cloning {git_url} into {} ...", repo_path.display());
        GitRepo::clone_from(git_url, &repo_path)?
    };

    if !repo.has_commits()? {
        scaffold_empty_repo(&repo)?;
    } else if !repo.path().join("manifest.yaml").exists() {
        println!("Repo has no manifest.yaml; creating a starter one.");
        std::fs::create_dir_all(repo.path().join("skills"))?;
        Manifest::new().save(&repo.path().join("manifest.yaml"))?;
        repo.add_all(&["skills", "manifest.yaml"])?;
        repo.commit("skillsync: add starter manifest")?;
        repo.push()?;
    }

    let config_path = config::config_file_path()?;
    config::write_file_config(&config_path, &resolved.file_config)?;
    println!("Wrote config to {}", config_path.display());

    // Link skills right away, like `skillsync sync` would (minus the pull -
    // we just cloned).
    let settings = Settings {
        repo_path: repo_path
            .canonicalize()
            .with_context(|| format!("could not resolve {}", repo_path.display()))?,
        targets: resolved.targets,
        profile: resolved.profile,
    };
    let manifest = Manifest::load(&settings.manifest_path())?;
    super::warn_unregistered(&manifest, &settings.repo_skills_dir())?;
    let auto = manifest.effective_auto_link(settings.profile.as_deref())?;
    for target in &settings.targets {
        let report =
            crate::linker::reconcile(&settings.repo_skills_dir(), &target.skills_dir, &auto)?;
        super::print_report(&report, target.harness.name());
    }
    println!("Done. Run `skillsync sync` any time to pull and re-link.");
    Ok(())
}

/// First machine, empty remote: create `skills/` and a starter
/// `manifest.yaml`, then commit and push so other machines can init too.
fn scaffold_empty_repo(repo: &GitRepo) -> Result<()> {
    println!("Remote repo is empty; scaffolding skills/ and manifest.yaml ...");
    let skills = repo.path().join("skills");
    std::fs::create_dir_all(&skills)?;
    // git does not track empty directories, so drop a .gitkeep inside.
    std::fs::write(skills.join(".gitkeep"), "")?;
    Manifest::new().save(&repo.path().join("manifest.yaml"))?;
    repo.add_all(&["skills", "manifest.yaml"])?;
    repo.commit("skillsync: initial scaffold")?;
    repo.push()?;
    println!("Pushed initial scaffold.");
    Ok(())
}
