//! A thin wrapper around the `git` command-line binary.
//!
//! skillsync shells out to `git` rather than linking a git library: the
//! operations are simple (clone, pull, add, commit, push) and the system
//! git binary already handles credentials, SSH agents, and config the way
//! the user expects.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anyhow::{bail, Context, Result};

pub struct GitRepo {
    path: PathBuf,
}

/// Output of a git command that we let fail gracefully.
pub struct GitResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> Result<GitResult> {
    let mut cmd = Command::new("git");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let output: Output = cmd
        .args(args)
        .output()
        .context("could not run `git` - is git installed and on PATH?")?;
    Ok(GitResult {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// `git clone --depth 1 [--branch <b>] <url> <dest>` into a caller-provided
/// directory. Returns the raw result so callers can turn failures (typo'd
/// URL, no access) into friendly user errors.
pub fn clone_shallow(url: &str, dest: &Path, branch: Option<&str>) -> Result<GitResult> {
    let dest_str = dest.to_string_lossy();
    let mut args = vec!["clone", "--depth", "1"];
    if let Some(branch) = branch {
        args.extend_from_slice(&["--branch", branch]);
    }
    args.extend_from_slice(&[url, &dest_str]);
    run_git(&args, None)
}

impl GitRepo {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        GitRepo { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `git clone <url> <dest>`. Creates parent directories first.
    pub fn clone_from(url: &str, dest: &Path) -> Result<GitRepo> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("could not create {}", parent.display()))?;
        }
        let dest_str = dest.to_string_lossy();
        let result = run_git(&["clone", url, &dest_str], None)?;
        if !result.success {
            bail!("git clone of {url} failed:\n{}", result.stderr.trim());
        }
        Ok(GitRepo::new(dest))
    }

    /// Run git in this repo, returning the raw result (success flag plus
    /// captured output). Used when the caller wants to react to failure.
    pub fn try_run(&self, args: &[&str]) -> Result<GitResult> {
        run_git(args, Some(&self.path))
    }

    /// Run git in this repo and treat a non-zero exit as a hard error.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let result = self.try_run(args)?;
        if !result.success {
            bail!(
                "git {} failed in {}:\n{}",
                args.join(" "),
                self.path.display(),
                result.stderr.trim()
            );
        }
        Ok(result.stdout)
    }

    pub fn is_repo(&self) -> bool {
        self.path.join(".git").exists()
    }

    pub fn origin_url(&self) -> Option<String> {
        let result = self.try_run(&["remote", "get-url", "origin"]).ok()?;
        result.success.then(|| result.stdout.trim().to_string())
    }

    /// Does the repo have at least one commit?
    pub fn has_commits(&self) -> Result<bool> {
        Ok(self
            .try_run(&["rev-parse", "--verify", "-q", "HEAD"])?
            .success)
    }

    /// Does the current branch track an upstream branch?
    pub fn has_upstream(&self) -> Result<bool> {
        Ok(self
            .try_run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])?
            .success)
    }

    /// `git status --porcelain` limited to the given paths. Returns one
    /// line per dirty or untracked file, e.g. `?? skills/foo/SKILL.md`.
    pub fn status_lines(&self, pathspecs: &[&str]) -> Result<Vec<String>> {
        let mut args = vec!["status", "--porcelain", "--"];
        args.extend_from_slice(pathspecs);
        Ok(self
            .run(&args)?
            .lines()
            .map(|line| line.to_string())
            .collect())
    }

    /// Stage all changes (including deletions) under the given paths.
    pub fn add_all(&self, pathspecs: &[&str]) -> Result<()> {
        for spec in pathspecs {
            let result = self.try_run(&["add", "--all", "--", spec])?;
            // A pathspec that matches nothing (e.g. manifest.yaml in a repo
            // that never had one) is fine; anything else is a real error.
            if !result.success && !result.stderr.contains("did not match any files") {
                bail!("git add {spec} failed:\n{}", result.stderr.trim());
            }
        }
        Ok(())
    }

    /// Are there staged changes waiting to be committed?
    pub fn has_staged_changes(&self) -> Result<bool> {
        Ok(!self.try_run(&["diff", "--cached", "--quiet"])?.success)
    }

    /// Paths of staged changes, relative to the repo root.
    pub fn staged_paths(&self) -> Result<Vec<String>> {
        Ok(self
            .run(&["diff", "--cached", "--name-only"])?
            .lines()
            .map(|line| line.to_string())
            .collect())
    }

    pub fn commit(&self, message: &str) -> Result<()> {
        self.run(&["commit", "-m", message])?;
        Ok(())
    }

    /// `git pull --ff-only --rebase=false`. Returns the failure output so
    /// callers can print tailored guidance instead of a raw git error.
    pub fn pull_ff_only(&self) -> Result<GitResult> {
        self.try_run(&["pull", "--ff-only", "--rebase=false"])
    }

    pub fn fetch(&self) -> Result<GitResult> {
        self.try_run(&["fetch", "--quiet"])
    }

    /// Push the current branch, setting upstream on first push.
    pub fn push(&self) -> Result<()> {
        if self.has_upstream()? {
            self.run(&["push"])?;
        } else {
            self.run(&["push", "-u", "origin", "HEAD"])?;
        }
        Ok(())
    }

    /// Commits (behind, ahead) relative to the upstream branch, based on
    /// already-fetched refs. Returns None when there is no upstream.
    pub fn behind_ahead(&self) -> Result<Option<(usize, usize)>> {
        if !self.has_upstream()? {
            return Ok(None);
        }
        let out = self.run(&["rev-list", "--left-right", "--count", "@{u}...HEAD"])?;
        let mut parts = out.split_whitespace();
        let behind = parts.next().unwrap_or("0").parse().unwrap_or(0);
        let ahead = parts.next().unwrap_or("0").parse().unwrap_or(0);
        Ok(Some((behind, ahead)))
    }
}
