//! Integration tests for `skillsync push`.

mod common;

use common::World;
use predicates::str::contains;

const BASIC_MANIFEST: &str = "version: 1
skills:
  pdf-tricks:
    auto_link: true
";

#[test]
fn push_commits_and_pushes_local_edits_visible_to_second_machine() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    std::fs::write(
        world.repo.join("skills/pdf-tricks/SKILL.md"),
        "---\nname: pdf-tricks\ndescription: edited on machine one\n---\n",
    )
    .unwrap();

    world
        .skillsync(&["push"])
        .assert()
        .success()
        .stdout(contains("Committed: skillsync: update pdf-tricks"))
        .stdout(contains("Pushed"));

    // A second machine pulls and sees the edit.
    let machine2 = world.clone_machine("machine2");
    let content = std::fs::read_to_string(machine2.join("skills/pdf-tricks/SKILL.md")).unwrap();
    assert!(content.contains("edited on machine one"));
}

#[test]
fn push_uses_the_custom_message_when_given() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    std::fs::write(world.repo.join("skills/pdf-tricks/extra.md"), "more").unwrap();
    world
        .skillsync(&["push", "-m", "teach pdf-tricks about forms"])
        .assert()
        .success()
        .stdout(contains("teach pdf-tricks about forms"));

    let log = world.git(&world.repo, &["log", "-1", "--format=%s"]);
    assert_eq!(log.trim(), "teach pdf-tricks about forms");
}

#[test]
fn push_with_no_changes_reports_up_to_date() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    world
        .skillsync(&["push"])
        .assert()
        .success()
        .stdout(contains("Nothing to push"));
}

#[test]
fn push_aborts_cleanly_on_divergent_histories() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    // Remote moves ahead via another machine.
    let machine2 = world.clone_machine("machine2");
    std::fs::write(
        machine2.join("skills/pdf-tricks/remote-edit.md"),
        "from machine two",
    )
    .unwrap();
    world.commit_and_push(&machine2, "remote edit");

    // Local machine edits too, then tries to push.
    std::fs::write(
        world.repo.join("skills/pdf-tricks/local-edit.md"),
        "from machine one",
    )
    .unwrap();

    world
        .skillsync(&["push"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("diverged"))
        .stderr(contains("Nothing was pushed"));

    // The remote still has machine2's commit as its tip: nothing half-done.
    let remote_tip = world.git(&world.remote, &["log", "-1", "--format=%s", "main"]);
    assert_eq!(remote_tip.trim(), "remote edit");

    // The local commit exists and is safe.
    let local_tip = world.git(&world.repo, &["log", "-1", "--format=%s"]);
    assert!(
        local_tip.contains("skillsync: update pdf-tricks"),
        "local commit should exist, got: {local_tip}"
    );
}

#[test]
fn push_fast_forwards_when_only_the_remote_moved() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    let machine2 = world.clone_machine("machine2");
    world.write_skill(&machine2, "pdf-tricks", "Updated remotely");
    world.commit_and_push(&machine2, "remote-only edit");

    // No local edits: push should just fast-forward and report no push needed.
    world.skillsync(&["push"]).assert().success();

    let content = std::fs::read_to_string(world.repo.join("skills/pdf-tricks/SKILL.md")).unwrap();
    assert!(content.contains("Updated remotely"));
}

#[test]
fn push_includes_manifest_changes() {
    let world = World::new();
    world.seed_remote(BASIC_MANIFEST, &["pdf-tricks"]);
    world.init();

    std::fs::write(
        world.repo.join("manifest.yaml"),
        "version: 1
skills:
  pdf-tricks:
    auto_link: false
",
    )
    .unwrap();

    world
        .skillsync(&["push"])
        .assert()
        .success()
        .stdout(contains("skillsync: update manifest"));

    let machine2 = world.clone_machine("machine2");
    let manifest = std::fs::read_to_string(machine2.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("auto_link: false"));
}
