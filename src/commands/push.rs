//! `skillsync push [-m <message>]` - commit skill edits and push.

use std::collections::BTreeSet;

use anyhow::Result;

use crate::config::Settings;
use crate::git::GitRepo;
use crate::user_bail;

pub fn run(settings: &Settings, message: Option<&str>) -> Result<()> {
    let repo = GitRepo::new(&settings.repo_path);

    repo.add_all(&["skills", "manifest.yaml"])?;
    let mut committed = false;
    if repo.has_staged_changes()? {
        let message = match message {
            Some(m) => m.to_string(),
            None => default_message(&repo.staged_paths()?),
        };
        repo.commit(&message)?;
        println!("Committed: {message}");
        committed = true;
    }

    // Integrate remote work before pushing. --ff-only means this only
    // succeeds when we have nothing local that diverges; if both sides
    // moved, we stop and let the user resolve it deliberately.
    let fetch = repo.fetch()?;
    if !fetch.success {
        user_bail!(
            "could not reach the remote:\n  {}\nCheck your network / remote settings, then run `skillsync push` again. Your commit (if any) is safe locally.",
            fetch.stderr.trim().replace('\n', "\n  ")
        );
    }
    if let Some((behind, _ahead)) = repo.behind_ahead()? {
        if behind > 0 {
            let pull = repo.pull_ff_only()?;
            if !pull.success {
                user_bail!(
                    "the remote has new commits that conflict with your local history (local and remote have diverged).\nNothing was pushed; your commit is safe locally. Resolve it in the repo, e.g.:\n  git -C {} pull --rebase\nthen run `skillsync push` again.",
                    settings.repo_path.display()
                );
            }
            println!("Pulled remote changes (fast-forward).");
        }
    }

    match repo.behind_ahead()? {
        Some((_, ahead)) if ahead > 0 => {
            repo.push()?;
            println!("Pushed {ahead} commit(s).");
        }
        None => {
            // No upstream yet (first push on a fresh branch).
            repo.push()?;
            println!("Pushed.");
        }
        _ => {
            if committed {
                // Should not happen: we just committed, so we must be ahead.
                repo.push()?;
                println!("Pushed.");
            } else {
                println!("Nothing to push; everything is up to date.");
            }
        }
    }
    Ok(())
}

/// Build `skillsync: update <names>` from the staged paths, naming each
/// touched skill once and "manifest" when manifest.yaml changed.
fn default_message(staged_paths: &[String]) -> String {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for path in staged_paths {
        if path == "manifest.yaml" {
            names.insert("manifest".to_string());
        } else if let Some(rest) = path.strip_prefix("skills/") {
            if let Some(skill) = rest.split('/').next() {
                if !skill.is_empty() && skill != ".gitkeep" {
                    names.insert(skill.to_string());
                }
            }
        }
    }
    if names.is_empty() {
        "skillsync: update".to_string()
    } else {
        format!(
            "skillsync: update {}",
            names.into_iter().collect::<Vec<_>>().join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::default_message;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn message_names_each_changed_skill_once() {
        let msg = default_message(&s(&[
            "skills/pdf-tricks/SKILL.md",
            "skills/pdf-tricks/notes.md",
            "skills/zsh-help/SKILL.md",
        ]));
        assert_eq!(msg, "skillsync: update pdf-tricks, zsh-help");
    }

    #[test]
    fn message_mentions_manifest_changes() {
        let msg = default_message(&s(&["manifest.yaml", "skills/foo/SKILL.md"]));
        assert_eq!(msg, "skillsync: update foo, manifest");
    }
}
