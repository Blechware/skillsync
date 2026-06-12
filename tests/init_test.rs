//! Integration tests for `skillsync init`.

mod common;

use common::World;
use predicates::str::contains;

const MANIFEST_WITH_ONE_AUTO_AND_ONE_OPT_IN: &str = "version: 1
skills:
  pdf-tricks:
    auto_link: true
  opt-in-skill:
    auto_link: false
";

#[test]
fn init_against_empty_remote_scaffolds_and_pushes_structure() {
    let world = World::new();

    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("scaffolding"));

    // The local clone has the expected layout.
    assert!(world.repo.join("skills").is_dir());
    assert!(world.repo.join("manifest.yaml").is_file());
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("version: 1"), "manifest was: {manifest}");

    // The local config file records the paths.
    let config = std::fs::read_to_string(world.config_file()).unwrap();
    assert!(config.contains("repo_path"), "config was: {config}");
    assert!(
        config.contains(world.repo.to_str().unwrap()),
        "config was: {config}"
    );

    // The scaffold was pushed: a fresh clone (second machine) sees it.
    let machine2 = world.clone_machine("machine2");
    assert!(machine2.join("manifest.yaml").is_file());
    assert!(machine2.join("skills").is_dir());
}

#[test]
fn init_against_populated_remote_links_all_auto_link_skills() {
    let world = World::new();
    world.seed_remote(
        MANIFEST_WITH_ONE_AUTO_AND_ONE_OPT_IN,
        &["pdf-tricks", "opt-in-skill"],
    );

    world.init();

    assert!(world.is_linked("pdf-tricks"), "pdf-tricks should be linked");
    assert!(
        !world.link_path("opt-in-skill").exists(),
        "opt-in skill must not be linked automatically"
    );
    // The symlink actually resolves to the skill content.
    let through_link =
        std::fs::read_to_string(world.link_path("pdf-tricks").join("SKILL.md")).unwrap();
    assert!(through_link.contains("Description of pdf-tricks"));
}

#[test]
fn init_fails_clearly_when_target_dir_is_not_the_expected_repo() {
    let world = World::new();
    std::fs::create_dir_all(&world.repo).unwrap();
    std::fs::write(world.repo.join("random.txt"), "not a repo").unwrap();

    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("not a git repository"));
}

#[test]
fn init_fails_when_target_dir_is_a_clone_of_a_different_remote() {
    let world = World::new();
    // Make `repo` a clone of some other remote.
    world.git(&world.root, &["init", "--bare", "-b", "main", "other.git"]);
    let other_url = world.root.join("other.git");
    world.git(&world.root, &["clone", other_url.to_str().unwrap(), "repo"]);

    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("origin is"));
}

#[test]
fn init_is_idempotent_when_repo_is_already_the_expected_clone() {
    let world = World::new();
    world.seed_remote(
        "version: 1\nskills:\n  pdf-tricks:\n    auto_link: true\n",
        &["pdf-tricks"],
    );
    world.init();

    // Running init again against the same remote succeeds and keeps links.
    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("reusing"));
    assert!(world.is_linked("pdf-tricks"));
}

#[test]
fn init_with_profile_stores_profile_in_config() {
    let world = World::new();
    world.seed_remote(
        "version: 1
skills:
  base-skill:
    auto_link: true
profiles:
  work:
    include: []
",
        &["base-skill"],
    );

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

    let config = std::fs::read_to_string(world.config_file()).unwrap();
    assert!(
        config.contains("profile = \"work\""),
        "config was: {config}"
    );
}
