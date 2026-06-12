//! Integration tests for `skillsync link` and `skillsync unlink`.

mod common;

use common::World;
use predicates::str::contains;

const MANIFEST_WITH_OPT_IN: &str = "version: 1
skills:
  auto-skill:
    auto_link: true
  opt-in-skill:
    auto_link: false
";

fn seeded_world() -> World {
    let world = World::new();
    world.seed_remote(MANIFEST_WITH_OPT_IN, &["auto-skill", "opt-in-skill"]);
    world.init();
    world
}

#[test]
fn link_creates_symlink_for_opt_in_skill() {
    let world = seeded_world();
    assert!(!world.link_path("opt-in-skill").exists());

    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .success();

    assert!(world.is_linked("opt-in-skill"));
    let content =
        std::fs::read_to_string(world.link_path("opt-in-skill").join("SKILL.md")).unwrap();
    assert!(content.contains("Description of opt-in-skill"));
}

#[test]
fn linked_opt_in_skill_survives_sync() {
    let world = seeded_world();
    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .success();

    world.skillsync(&["sync"]).assert().success();

    assert!(
        world.is_linked("opt-in-skill"),
        "sync must not remove a deliberately linked opt-in skill"
    );
}

#[test]
fn link_refuses_unknown_skill() {
    let world = seeded_world();
    world
        .skillsync(&["link", "no-such-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("no skill named 'no-such-skill'"));
}

#[test]
fn link_refuses_to_clobber_a_real_directory() {
    let world = seeded_world();
    let occupied = world.skills_dir.join("opt-in-skill");
    std::fs::create_dir_all(&occupied).unwrap();
    std::fs::write(occupied.join("SKILL.md"), "user's own content").unwrap();

    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("not managed by skillsync"));

    // The user's directory is untouched.
    assert_eq!(
        std::fs::read_to_string(occupied.join("SKILL.md")).unwrap(),
        "user's own content"
    );
}

#[test]
fn link_refuses_to_clobber_a_symlink_pointing_elsewhere() {
    let world = seeded_world();
    let elsewhere = world.home.join("some-other-place");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, world.skills_dir.join("opt-in-skill")).unwrap();

    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("not managed by skillsync"));

    // The foreign symlink still points where the user aimed it.
    let dest = std::fs::read_link(world.skills_dir.join("opt-in-skill")).unwrap();
    assert_eq!(dest, elsewhere);
}

#[test]
fn unlink_removes_a_managed_symlink_but_keeps_the_skill_in_the_repo() {
    let world = seeded_world();
    assert!(world.is_linked("auto-skill"));

    world
        .skillsync(&["unlink", "auto-skill"])
        .assert()
        .success();

    assert!(
        std::fs::symlink_metadata(world.link_path("auto-skill")).is_err(),
        "symlink should be gone"
    );
    assert!(
        world.repo.join("skills/auto-skill/SKILL.md").is_file(),
        "the skill content must stay in the repo"
    );
}

#[test]
fn unlink_refuses_to_remove_unmanaged_entries() {
    let world = seeded_world();
    let mine = world.skills_dir.join("hand-rolled");
    std::fs::create_dir_all(&mine).unwrap();

    world
        .skillsync(&["unlink", "hand-rolled"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("refusing"));

    assert!(mine.is_dir(), "unmanaged directory must survive unlink");
}

#[test]
fn unlink_of_a_skill_that_is_not_linked_is_a_no_op() {
    let world = seeded_world();
    world
        .skillsync(&["unlink", "opt-in-skill"])
        .assert()
        .success()
        .stdout(contains("not linked"));
}
