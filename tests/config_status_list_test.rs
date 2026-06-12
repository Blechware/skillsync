//! Integration tests for config precedence (flag > env > file) and the
//! read-only `status` / `list` commands.

mod common;

use common::World;
use predicates::str::contains;

const BASIC_MANIFEST: &str = "version: 1
skills:
  pdf-tricks:
    auto_link: true
  opt-in-skill:
    auto_link: false
";

#[test]
fn env_vars_override_the_config_file() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    // The config file points at the real repo, but the env var points at a
    // path that does not exist - the env var must win.
    world
        .skillsync(&["status"])
        .env("SKILLSYNC_REPO", "/definitely/not/a/repo")
        .assert()
        .failure()
        .code(1)
        .stderr(contains("/definitely/not/a/repo"));
}

#[test]
fn flags_override_env_vars() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    // Bogus env var, correct flag: the flag must win and the command work.
    world
        .skillsync(&["status", "--repo", world.repo.to_str().unwrap()])
        .env("SKILLSYNC_REPO", "/definitely/not/a/repo")
        .assert()
        .success();
}

#[test]
fn skills_dir_env_var_redirects_where_links_are_created() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    let alt_dir = world.home.join("alt-skills");
    world
        .skillsync(&["link", "opt-in-skill"])
        .env("SKILLSYNC_SKILLS_DIR", &alt_dir)
        .assert()
        .success();

    let link = alt_dir.join("opt-in-skill");
    assert!(
        std::fs::symlink_metadata(&link)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        "link should be created in the env-specified dir"
    );
    assert!(
        !world.link_path("opt-in-skill").exists(),
        "default skills dir must be untouched"
    );
}

#[test]
fn status_reports_repo_profile_links_and_unmanaged_entries() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    let unmanaged = world.skills_dir.join("hand-rolled");
    std::fs::create_dir_all(&unmanaged).unwrap();

    world
        .skillsync(&["status"])
        .assert()
        .success()
        .stdout(contains(world.repo.to_str().unwrap()))
        .stdout(contains("git:       clean"))
        .stdout(contains("pdf-tricks"))
        .stdout(contains("linked"))
        .stdout(contains("opt-in"))
        .stdout(contains("hand-rolled"));
}

#[test]
fn status_shows_dirty_files_and_suggests_push() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    std::fs::write(world.repo.join("skills/pdf-tricks/draft.md"), "wip").unwrap();

    world
        .skillsync(&["status"])
        .assert()
        .success()
        .stdout(contains("dirty"))
        .stdout(contains("skills/pdf-tricks/draft.md"))
        .stdout(contains("skillsync push"));
}

#[test]
fn list_shows_auto_flag_link_state_and_description() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "opt-in-skill"]);
    world.init();

    world
        .skillsync(&["list"])
        .assert()
        .success()
        .stdout(contains("pdf-tricks"))
        .stdout(contains("auto"))
        .stdout(contains("linked"))
        .stdout(contains("opt-in-skill"))
        .stdout(contains("not linked"))
        .stdout(contains("Description of pdf-tricks"));
}

#[test]
fn commands_fail_helpfully_before_init() {
    let world = World::new();
    // No init: no config file, no repo.
    world
        .skillsync(&["sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("skillsync init"));
}
