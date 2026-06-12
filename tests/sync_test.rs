//! Integration tests for `skillsync sync`, including profiles and the
//! unregistered-skill warning.

mod common;

use common::World;
use predicates::str::contains;

const BASIC_MANIFEST: &str = "version: 1
skills:
  pdf-tricks:
    auto_link: true
";

#[test]
fn sync_refuses_when_working_tree_is_dirty() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    // Edit a skill locally (as the user would, through the symlink or repo).
    std::fs::write(
        world.repo.join("skills/pdf-tricks/SKILL.md"),
        "---\nname: pdf-tricks\ndescription: edited locally\n---\n",
    )
    .unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("uncommitted changes"))
        .stderr(contains("skills/pdf-tricks/SKILL.md"))
        .stderr(contains("skillsync push"));
}

#[test]
fn sync_refuses_when_skills_dir_has_untracked_files() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    std::fs::write(world.repo.join("skills/pdf-tricks/notes.txt"), "untracked").unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("skills/pdf-tricks/notes.txt"));
}

#[test]
fn sync_picks_up_skill_added_on_another_machine() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();
    assert!(!world.link_path("new-skill").exists());

    // "Second machine" adds a skill and registers it as auto-link.
    let machine2 = world.clone_machine("machine2");
    world.write_skill(&machine2, "new-skill", "Added remotely");
    std::fs::write(
        machine2.join("manifest.yaml"),
        "version: 1
skills:
  pdf-tricks:
    auto_link: true
  new-skill:
    auto_link: true
",
    )
    .unwrap();
    world.commit_and_push(&machine2, "add new-skill");

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("linked:    new-skill"));

    assert!(world.is_linked("new-skill"));
    assert!(world.is_linked("pdf-tricks"), "existing link must survive");
}

#[test]
fn sync_removes_symlink_for_skill_deleted_remotely() {
    let world = World::new();
    world.seed_remote(
        "version: 1
skills:
  pdf-tricks:
    auto_link: true
  old-skill:
    auto_link: true
",
        &["pdf-tricks", "old-skill"],
    );
    world.init();
    assert!(world.is_linked("old-skill"));

    // "Second machine" deletes the skill and unregisters it.
    let machine2 = world.clone_machine("machine2");
    world.git(&machine2, &["rm", "-r", "skills/old-skill"]);
    std::fs::write(machine2.join("manifest.yaml"), BASIC_MANIFEST).unwrap();
    world.commit_and_push(&machine2, "remove old-skill");

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("removed:   old-skill"));

    assert!(
        std::fs::symlink_metadata(world.link_path("old-skill")).is_err(),
        "broken symlink should have been removed"
    );
    assert!(world.is_linked("pdf-tricks"));
}

#[test]
fn sync_leaves_unmanaged_real_directories_untouched_and_reports_them() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    // A skill the user manages by hand, outside skillsync.
    let local = world.skills_dir.join("my-local-skill");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join("SKILL.md"), "local content").unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("unmanaged: my-local-skill"));

    assert!(local.is_dir(), "unmanaged directory must not be touched");
    assert_eq!(
        std::fs::read_to_string(local.join("SKILL.md")).unwrap(),
        "local content"
    );
}

#[test]
fn sync_warns_about_skill_directories_missing_from_manifest() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks", "unregistered-skill"]);
    world.init();

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("'unregistered-skill'"))
        .stdout(contains("not in manifest.yaml"));

    // Treated as auto_link: false, so it is not linked.
    assert!(!world.link_path("unregistered-skill").exists());
}

#[test]
fn sync_refuses_on_diverged_history_without_touching_anything() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    // Create a local commit and a different remote commit.
    std::fs::write(world.repo.join("skills/pdf-tricks/local.txt"), "local").unwrap();
    world.git(&world.repo, &["add", "--all"]);
    world.git(&world.repo, &["commit", "-m", "local change"]);

    let machine2 = world.clone_machine("machine2");
    std::fs::write(machine2.join("skills/pdf-tricks/remote.txt"), "remote").unwrap();
    world.commit_and_push(&machine2, "remote change");

    world
        .skillsync(&["sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("diverged"));
}

const PROFILE_MANIFEST: &str = "version: 1
skills:
  base-skill:
    auto_link: true
  work-only-skill:
    auto_link: true
  laravel-conventions:
    auto_link: false
profiles:
  work:
    include: [laravel-conventions]
  home:
    exclude: [work-only-skill]
";

const PROFILE_SKILLS: &[&str] = &["base-skill", "work-only-skill", "laravel-conventions"];

#[test]
fn profile_include_adds_an_opt_in_skill_to_the_auto_link_set() {
    let world = World::new();
    world.seed_remote(PROFILE_MANIFEST, PROFILE_SKILLS);

    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
            "--profile",
            "work",
        ])
        .assert()
        .success();

    assert!(world.is_linked("base-skill"));
    assert!(world.is_linked("work-only-skill"));
    assert!(
        world.is_linked("laravel-conventions"),
        "profile include must link the opt-in skill"
    );
}

#[test]
fn profile_exclude_removes_an_auto_link_skill_from_the_set() {
    let world = World::new();
    world.seed_remote(PROFILE_MANIFEST, PROFILE_SKILLS);

    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
            "--profile",
            "home",
        ])
        .assert()
        .success();

    assert!(world.is_linked("base-skill"));
    assert!(
        !world.link_path("work-only-skill").exists(),
        "excluded skill must not be linked"
    );
    assert!(!world.link_path("laravel-conventions").exists());
}

#[test]
fn sync_fails_helpfully_when_configured_profile_is_not_in_manifest() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    // Point the local config at a profile the manifest does not define.
    let config = std::fs::read_to_string(world.config_file()).unwrap();
    std::fs::write(
        world.config_file(),
        format!("{config}profile = \"missing\"\n"),
    )
    .unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("profile 'missing'"));
}
