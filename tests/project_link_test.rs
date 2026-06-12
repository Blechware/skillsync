//! Integration tests for `skillsync link/unlink <skill> --project [path]`.

mod common;

use std::path::PathBuf;

use common::World;
use predicates::str::contains;

const MANIFEST: &str = "version: 1
skills:
  shared-skill:
    auto_link: false
";

/// A world with one opt-in skill in the repo plus a fake project: a git
/// repo at `<root>/project` with a nested `src/deep` subdirectory.
fn world_with_project() -> (World, PathBuf) {
    let world = World::new();
    world.seed_remote(MANIFEST, &["shared-skill"]);
    world.init();

    let project = world.root.join("project");
    std::fs::create_dir_all(project.join("src").join("deep")).unwrap();
    world.git(&project, &["init", "-q"]);
    (world, project)
}

fn project_link(project: &std::path::Path, skill: &str) -> PathBuf {
    project.join(".claude").join("skills").join(skill)
}

#[test]
fn link_project_creates_symlink_and_gitignore_entry() {
    let (world, project) = world_with_project();

    world
        .skillsync(&[
            "link",
            "shared-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("Linked"))
        .stdout(contains(".gitignore"));

    // The symlink resolves to the shared skill content.
    let content =
        std::fs::read_to_string(project_link(&project, "shared-skill").join("SKILL.md")).unwrap();
    assert!(content.contains("Description of shared-skill"));

    // The link path is gitignored.
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert!(
        gitignore.contains(".claude/skills/shared-skill"),
        "gitignore was: {gitignore}"
    );

    // git agrees the link is ignored: nothing under .claude shows up.
    let status = world.git(&project, &["status", "--porcelain"]);
    assert!(
        !status.contains(".claude"),
        "git must not see the link, status was: {status}"
    );
}

#[test]
fn linking_twice_does_not_duplicate_the_gitignore_entry() {
    let (world, project) = world_with_project();
    let project_arg = project.to_str().unwrap();

    world
        .skillsync(&["link", "shared-skill", "--project", project_arg])
        .assert()
        .success();
    world
        .skillsync(&["link", "shared-skill", "--project", project_arg])
        .assert()
        .success()
        .stdout(contains("already linked"));

    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert_eq!(
        gitignore.matches(".claude/skills/shared-skill").count(),
        1,
        "gitignore was: {gitignore}"
    );
}

#[test]
fn link_project_appends_to_an_existing_gitignore_without_rewriting_it() {
    let (world, project) = world_with_project();
    std::fs::write(project.join(".gitignore"), "node_modules\n/dist\n").unwrap();

    world
        .skillsync(&[
            "link",
            "shared-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success();

    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert_eq!(
        gitignore,
        "node_modules\n/dist\n.claude/skills/shared-skill\n"
    );
}

#[test]
fn link_project_walks_up_from_a_subdirectory_to_the_git_root() {
    let (world, project) = world_with_project();
    let nested = project.join("src").join("deep");

    world
        .skillsync(&[
            "link",
            "shared-skill",
            "--project",
            nested.to_str().unwrap(),
        ])
        .assert()
        .success();

    assert!(
        project_link(&project, "shared-skill").exists(),
        "link should be at the project root, not in the subdirectory"
    );
    assert!(!nested.join(".claude").exists());
    assert!(project.join(".gitignore").is_file());
}

#[test]
fn link_project_defaults_to_the_current_directory() {
    let (world, project) = world_with_project();

    world
        .skillsync(&["link", "shared-skill", "--project"])
        .current_dir(&project)
        .assert()
        .success();

    assert!(project_link(&project, "shared-skill").exists());
}

#[test]
fn link_project_refuses_to_clobber_unmanaged_entries() {
    let (world, project) = world_with_project();
    let occupied = project_link(&project, "shared-skill");
    std::fs::create_dir_all(&occupied).unwrap();
    std::fs::write(occupied.join("SKILL.md"), "project's own version").unwrap();

    world
        .skillsync(&[
            "link",
            "shared-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("not managed by skillsync"));

    assert_eq!(
        std::fs::read_to_string(occupied.join("SKILL.md")).unwrap(),
        "project's own version"
    );
}

#[test]
fn link_project_rejects_unknown_skills_and_missing_paths() {
    let (world, project) = world_with_project();

    world
        .skillsync(&[
            "link",
            "no-such-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("no skill named"));

    world
        .skillsync(&["link", "shared-skill", "--project", "/no/such/project"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("does not exist"));
}

#[test]
fn unlink_project_removes_link_and_gitignore_line() {
    let (world, project) = world_with_project();
    let project_arg = project.to_str().unwrap();
    std::fs::write(project.join(".gitignore"), "node_modules\n").unwrap();

    world
        .skillsync(&["link", "shared-skill", "--project", project_arg])
        .assert()
        .success();
    world
        .skillsync(&["unlink", "shared-skill", "--project", project_arg])
        .assert()
        .success()
        .stdout(contains("Unlinked"));

    assert!(
        std::fs::symlink_metadata(project_link(&project, "shared-skill")).is_err(),
        "project link should be gone"
    );
    // Other gitignore lines survive; ours is gone.
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert_eq!(gitignore, "node_modules\n");
    // The skill itself is untouched in the repo and still linkable.
    assert!(world.repo.join("skills/shared-skill/SKILL.md").is_file());
}

#[test]
fn unlink_project_refuses_unmanaged_entries() {
    let (world, project) = world_with_project();
    let occupied = project_link(&project, "shared-skill");
    std::fs::create_dir_all(&occupied).unwrap();

    world
        .skillsync(&[
            "unlink",
            "shared-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("refusing"));

    assert!(occupied.is_dir());
}

#[test]
fn global_link_still_works_without_the_project_flag() {
    let (world, _project) = world_with_project();

    world
        .skillsync(&["link", "shared-skill"])
        .assert()
        .success();

    assert!(world.is_linked("shared-skill"));
}
