//! Integration tests for `skillsync add`.

mod common;

use common::World;
use predicates::str::contains;

#[test]
fn add_scaffolds_registers_and_links_a_new_skill() {
    let world = World::new();
    world.init(); // empty remote, scaffolded by init

    world
        .skillsync(&["add", "my-new-skill"])
        .assert()
        .success()
        .stdout(contains("skillsync push"));

    // Scaffolded in the repo with a frontmatter template.
    let skill_md = world.repo.join("skills/my-new-skill/SKILL.md");
    let content = std::fs::read_to_string(&skill_md).unwrap();
    assert!(
        content.starts_with("---\n"),
        "missing frontmatter: {content}"
    );
    assert!(content.contains("name: my-new-skill"));
    assert!(content.contains("description:"));

    // Registered in the manifest as auto-link.
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("my-new-skill"), "manifest: {manifest}");
    assert!(manifest.contains("auto_link: true"), "manifest: {manifest}");

    // Linked into the Claude skills dir.
    assert!(world.is_linked("my-new-skill"));

    // And a later push publishes it.
    world.skillsync(&["push"]).assert().success();
    let machine2 = world.clone_machine("machine2");
    assert!(machine2.join("skills/my-new-skill/SKILL.md").is_file());
}

#[test]
fn add_with_no_auto_link_registers_skill_as_opt_in() {
    let world = World::new();
    world.init();

    world
        .skillsync(&["add", "optional-skill", "--no-auto-link"])
        .assert()
        .success();

    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(
        manifest.contains("auto_link: false"),
        "manifest: {manifest}"
    );
    // Still linked on this machine, where it was created.
    assert!(world.is_linked("optional-skill"));
}

#[test]
fn add_rejects_invalid_skill_names() {
    let world = World::new();
    world.init();

    for bad_name in ["UpperCase", "has space", "trailing-", "a--b"] {
        world
            .skillsync(&["add", bad_name])
            .assert()
            .failure()
            .code(1)
            .stderr(contains("invalid skill name"));
    }
}

#[test]
fn add_refuses_when_skill_already_exists() {
    let world = World::new();
    world.init();
    world.skillsync(&["add", "my-skill"]).assert().success();

    world
        .skillsync(&["add", "my-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("already exists"));
}
