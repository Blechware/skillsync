//! skillsync - sync Claude Code and OpenCode skills across machines via git + symlinks.

mod commands;
mod config;
mod errors;
mod fsutil;
mod git;
mod linker;
mod manifest;
mod project_link;
mod skillmd;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::errors::UserError;

#[derive(Parser)]
#[command(
    name = "skillsync",
    version,
    about = "Sync Claude Code and OpenCode skills across machines via a git repo and symlinks"
)]
struct Cli {
    /// Path of the skills repo (overrides config and SKILLSYNC_REPO)
    #[arg(long, global = true, value_name = "DIR")]
    repo: Option<PathBuf>,

    /// Path of the Claude skills dir (overrides config and SKILLSYNC_SKILLS_DIR)
    #[arg(long, global = true, value_name = "DIR")]
    skills_dir: Option<PathBuf>,

    /// Path of the OpenCode skills dir (overrides config and SKILLSYNC_OPENCODE_SKILLS_DIR)
    #[arg(long, global = true, value_name = "DIR")]
    opencode_skills_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Clone the skills repo, write local config, and link skills
    Init {
        /// Git URL of the skills repo
        git_url: String,
        /// Where to clone the repo (default: ~/.claude-skills)
        #[arg(long, value_name = "DIR")]
        path: Option<PathBuf>,
        /// Manifest profile to activate on this machine
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
        /// Enable a target harness (repeatable; default: claude)
        #[arg(long = "target", value_name = "NAME", action = clap::ArgAction::Append)]
        target: Vec<String>,
    },
    /// Pull the repo and reconcile symlinks
    Sync,
    /// Commit local skill edits and push them
    Push {
        /// Commit message (default: "skillsync: update <changed skills>")
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Scaffold a new skill in the repo, register and link it
    Add {
        /// Skill name (lowercase letters, digits, hyphens)
        name: String,
        /// Register the skill as opt-in instead of auto-link
        #[arg(long)]
        no_auto_link: bool,
    },
    /// Import a skill from a git repository URL (vendored snapshot)
    Import {
        /// Git URL of the repo containing the skill
        url: String,
        /// Skill name (default: SKILL.md frontmatter name, then repo name)
        #[arg(long)]
        name: Option<String>,
        /// Subdirectory inside the repo that holds the skill
        #[arg(long, value_name = "SUBDIR")]
        path: Option<String>,
        /// Register the skill as opt-in instead of auto-link
        #[arg(long)]
        no_auto_link: bool,
    },
    /// Re-fetch an imported skill from its recorded source URL
    Update {
        /// Skill name
        skill: String,
    },
    /// Move an existing skill directory into the repo, leaving a symlink
    Adopt {
        /// Path of the existing skill directory
        path: PathBuf,
        /// Also register the skill in the manifest with auto_link: true
        #[arg(long)]
        register: bool,
    },
    /// Symlink an opt-in skill into the Claude skills dir
    Link {
        /// Skill name
        skill: String,
        /// Link into a project's .claude/skills/ or .opencode/skills/ instead (default: current dir)
        #[arg(long, value_name = "PATH", num_args = 0..=1, default_missing_value = ".")]
        project: Option<PathBuf>,
        /// Target harness to link (repeatable; default: all enabled targets)
        #[arg(long = "target", value_name = "NAME", action = clap::ArgAction::Append)]
        target: Vec<String>,
    },
    /// Remove a managed symlink from a target skills dir
    Unlink {
        /// Skill name
        skill: String,
        /// Unlink from a project's .claude/skills/ or .opencode/skills/ instead (default: current dir)
        #[arg(long, value_name = "PATH", num_args = 0..=1, default_missing_value = ".")]
        project: Option<PathBuf>,
        /// Target harness to unlink (repeatable; default: all enabled targets)
        #[arg(long = "target", value_name = "NAME", action = clap::ArgAction::Append)]
        target: Vec<String>,
    },
    /// Show repo, git, and link state
    Status,
    /// List all skills in the repo
    List,
}

fn main() {
    let cli = Cli::parse();
    let exit_code = match run(cli) {
        Ok(()) => 0,
        Err(err) if err.is::<UserError>() => {
            eprintln!("error: {err}");
            1
        }
        Err(err) => {
            eprintln!("unexpected error: {err:#}");
            2
        }
    };
    std::process::exit(exit_code);
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Init {
            git_url,
            path,
            profile,
            target,
        } => commands::init::run(
            &git_url,
            path,
            cli.repo,
            cli.skills_dir,
            cli.opencode_skills_dir,
            profile,
            &target,
        ),
        Command::Sync => commands::sync::run(&settings(
            &cli.repo,
            &cli.skills_dir,
            &cli.opencode_skills_dir,
        )?),
        Command::Push { message } => commands::push::run(
            &settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?,
            message.as_deref(),
        ),
        Command::Add {
            ref name,
            no_auto_link,
        } => commands::add::run(
            &settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?,
            name,
            !no_auto_link,
        ),
        Command::Import {
            ref url,
            ref name,
            ref path,
            no_auto_link,
        } => commands::import::run(
            &settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?,
            url,
            name.as_deref(),
            path.as_deref(),
            !no_auto_link,
        ),
        Command::Update { ref skill } => commands::update::run(
            &settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?,
            skill,
        ),
        Command::Adopt { ref path, register } => commands::adopt::run(
            &settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?,
            path,
            register,
        ),
        Command::Link {
            ref skill,
            ref project,
            ref target,
        } => {
            let settings = settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?;
            match project {
                Some(path) => project_link::link(&settings, skill, path, target),
                None => commands::link::link(&settings, skill, target),
            }
        }
        Command::Unlink {
            ref skill,
            ref project,
            ref target,
        } => {
            let settings = settings(&cli.repo, &cli.skills_dir, &cli.opencode_skills_dir)?;
            match project {
                Some(path) => project_link::unlink(&settings, skill, path, target),
                None => commands::link::unlink(&settings, skill, target),
            }
        }
        Command::Status => commands::status::run(&settings(
            &cli.repo,
            &cli.skills_dir,
            &cli.opencode_skills_dir,
        )?),
        Command::List => commands::list::run(&settings(
            &cli.repo,
            &cli.skills_dir,
            &cli.opencode_skills_dir,
        )?),
    }
}

fn settings(
    repo: &Option<PathBuf>,
    skills_dir: &Option<PathBuf>,
    opencode_skills_dir: &Option<PathBuf>,
) -> anyhow::Result<config::Settings> {
    config::load_settings(
        repo.clone(),
        skills_dir.clone(),
        opencode_skills_dir.clone(),
    )
}
