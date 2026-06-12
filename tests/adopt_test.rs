//! Integration tests for `skillsync adopt`.

mod common;

use common::World;
use predicates::str::contains;

/// Create a real (non-symlink) skill directory in the Claude skills dir,
/// as a user would have before using skillsync.
fn create_real_skill(world: &World, name: &str) -> std::path::PathBuf {
    let dir = world.skills_dir.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: pre-existing skill\n---\n"),
    )
    .unwrap();
    std::fs::write(dir.join("helper.py"), "print('hi')\n").unwrap();
    dir
}

#[test]
fn adopt_moves_directory_into_repo_and_leaves_working_symlink() {
    let world = World::new();
    world.init();
    let original = create_real_skill(&world, "existing-skill");

    world
        .skillsync(&["adopt", original.to_str().unwrap(), "--register"])
        .assert()
        .success()
        .stdout(contains("skillsync push"));

    // Content now lives in the repo, including secondary files.
    let in_repo = world.repo.join("skills/existing-skill");
    assert!(in_repo.join("SKILL.md").is_file());
    assert!(in_repo.join("helper.py").is_file());

    // The original location is now a symlink that still resolves.
    let meta = std::fs::symlink_metadata(&original).unwrap();
    assert!(
        meta.file_type().is_symlink(),
        "original should be a symlink"
    );
    let through_link = std::fs::read_to_string(original.join("SKILL.md")).unwrap();
    assert!(through_link.contains("pre-existing skill"));

    // --register added it to the manifest as auto-link.
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("existing-skill"), "manifest: {manifest}");
    assert!(manifest.contains("auto_link: true"), "manifest: {manifest}");

    // Push publishes the adopted skill.
    world.skillsync(&["push"]).assert().success();
    let machine2 = world.clone_machine("machine2");
    assert!(machine2.join("skills/existing-skill/helper.py").is_file());
}

#[test]
fn adopt_without_register_warns_that_manifest_is_untouched() {
    let world = World::new();
    world.init();
    let original = create_real_skill(&world, "quiet-skill");

    world
        .skillsync(&["adopt", original.to_str().unwrap()])
        .assert()
        .success()
        .stdout(contains("Not registered"));

    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(
        !manifest.contains("quiet-skill"),
        "manifest should be untouched: {manifest}"
    );
}

#[test]
fn adopt_refuses_when_skill_name_already_exists_in_repo() {
    let world = World::new();
    world.init();
    world.skillsync(&["add", "taken-name"]).assert().success();

    // A different real directory with the same name elsewhere.
    let other = world.home.join("elsewhere").join("taken-name");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("SKILL.md"), "other content").unwrap();

    world
        .skillsync(&["adopt", other.to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("already exists in the repo"));

    // The original directory was not moved.
    assert!(other.join("SKILL.md").is_file());
}

#[test]
fn adopt_refuses_symlinks_and_missing_paths() {
    let world = World::new();
    world.init();
    world.skillsync(&["add", "linked-skill"]).assert().success();

    // The managed symlink created by `add` is not adoptable.
    world
        .skillsync(&["adopt", world.link_path("linked-skill").to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("symlink"));

    world
        .skillsync(&["adopt", "/nonexistent/path"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("does not exist"));
}
