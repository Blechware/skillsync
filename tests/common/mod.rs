//! Shared harness for integration tests.
//!
//! Every test gets a fully isolated world inside a temp directory:
//!
//! ```text
//! <tmp>/
//!   home/                 fake $HOME (gitconfig, ~/.config, ~/.claude/skills)
//!   remote.git/           bare git repo playing the role of GitHub
//!   repo/                 where skillsync clones the skills repo
//!   <machine>/            extra clones simulating other machines
//! ```
//!
//! The real `skillsync` binary is driven through `assert_cmd` with `HOME`
//! pointing at the fake home, so config files, git identity, and default
//! paths all stay inside the temp directory.

#![allow(dead_code, clippy::new_without_default)]

use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use assert_cmd::Command;
use tempfile::TempDir;

pub struct World {
    _tmp: TempDir,
    pub root: PathBuf,
    pub home: PathBuf,
    pub remote: PathBuf,
    pub repo: PathBuf,
    pub skills_dir: PathBuf,
    pub opencode_skills_dir: PathBuf,
}

impl World {
    pub fn new() -> World {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().to_path_buf();
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join(".gitconfig"),
            "[user]\n\tname = Test User\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();

        let world = World {
            remote: root.join("remote.git"),
            repo: root.join("repo"),
            skills_dir: home.join(".claude").join("skills"),
            opencode_skills_dir: home.join(".config").join("opencode").join("skills"),
            root: root.clone(),
            home,
            _tmp: tmp,
        };
        world.git(&root, &["init", "--bare", "-b", "main", "remote.git"]);
        world
    }

    pub fn remote_url(&self) -> String {
        self.remote.to_string_lossy().into_owned()
    }

    /// A `skillsync` command wired to the isolated HOME.
    pub fn skillsync(&self, args: &[&str]) -> Command {
        let mut cmd = Command::cargo_bin("skillsync").unwrap();
        cmd.env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("SKILLSYNC_REPO")
            .env_remove("SKILLSYNC_SKILLS_DIR")
            .env_remove("SKILLSYNC_OPENCODE_SKILLS_DIR")
            .args(args);
        cmd
    }

    /// Run `skillsync init` against the test remote; panic if it fails.
    pub fn init(&self) {
        self.init_with_targets(&[]);
    }

    /// Run `skillsync init` with one `--target` flag per entry.
    pub fn init_with_targets(&self, targets: &[&str]) {
        let mut args: Vec<String> = vec![
            "init".to_string(),
            self.remote_url(),
            "--path".to_string(),
            self.repo.to_string_lossy().into_owned(),
        ];
        for target in targets {
            args.push("--target".to_string());
            args.push(target.to_string());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.skillsync(&refs).assert().success();
    }

    /// Rewrite `targets` in the machine-local config file.
    pub fn set_config_targets(&self, targets: &[&str]) {
        let path = self.config_file();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut value: toml::Value = toml::from_str(&text).unwrap();
        let table = value.as_table_mut().unwrap();
        table.insert(
            "targets".to_string(),
            toml::Value::Array(
                targets
                    .iter()
                    .map(|t| toml::Value::String(t.to_string()))
                    .collect(),
            ),
        );
        std::fs::write(&path, toml::to_string(&value).unwrap()).unwrap();
    }

    /// Turn on the OpenCode target in an existing config (alongside Claude).
    pub fn enable_opencode_target(&self) {
        self.set_config_targets(&["claude", "opencode"]);
    }

    /// Run a git command in `dir` with the isolated HOME; panic on failure.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = StdCommand::new("git")
            .current_dir(dir)
            .env("HOME", &self.home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} in {} failed:\n{}",
            dir.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Clone the remote into `<root>/<name>`, simulating another machine.
    pub fn clone_machine(&self, name: &str) -> PathBuf {
        self.git(&self.root, &["clone", &self.remote_url(), name]);
        self.root.join(name)
    }

    /// Stage everything in `clone`, commit, and push to the remote.
    pub fn commit_and_push(&self, clone: &Path, message: &str) {
        self.git(clone, &["add", "--all"]);
        self.git(clone, &["commit", "-m", message]);
        self.git(clone, &["push", "origin", "HEAD"]);
    }

    /// Write `<base>/skills/<name>/SKILL.md` with standard frontmatter.
    pub fn write_skill(&self, base: &Path, name: &str, description: &str) {
        let dir = base.join("skills").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n\n# {name}\n"),
        )
        .unwrap();
    }

    /// Populate the bare remote with skills and a manifest, using a
    /// temporary clone (as the "first machine" would have done).
    pub fn seed_remote(&self, manifest_yaml: &str, skills: &[&str]) {
        let seed = self.clone_machine("seed");
        for name in skills {
            self.write_skill(&seed, name, &format!("Description of {name}"));
        }
        std::fs::write(seed.join("manifest.yaml"), manifest_yaml).unwrap();
        self.commit_and_push(&seed, "seed skills repo");
    }

    /// Path of the (expected) symlink in the Claude skills dir.
    pub fn link_path(&self, name: &str) -> PathBuf {
        self.skills_dir.join(name)
    }

    /// Is `<dir>/<name>` a working symlink into the repo's skills/?
    pub fn is_linked_in(&self, dir: &Path, name: &str) -> bool {
        let link = dir.join(name);
        let is_symlink = link
            .symlink_metadata()
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if !is_symlink {
            return false;
        }
        let dest = std::fs::read_link(&link).unwrap();
        dest.starts_with(self.repo.canonicalize().unwrap().join("skills")) && dest.exists()
    }

    /// Is `<claude_skills_dir>/<name>` a working symlink into the repo?
    pub fn is_linked(&self, name: &str) -> bool {
        self.is_linked_in(&self.skills_dir, name)
    }

    /// The machine-local config file written by `init`.
    pub fn config_file(&self) -> PathBuf {
        self.home
            .join(".config")
            .join("skillsync")
            .join("config.toml")
    }
}
