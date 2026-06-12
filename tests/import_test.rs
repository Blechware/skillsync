//! Integration tests for `skillsync import <git-url>` and
//! `skillsync update <skill>`.

mod common;

use std::path::{Path, PathBuf};

use common::World;
use predicates::str::contains;

/// Create a local git repo at `<root>/<name>` with the given files,
/// committed - this plays the role of the third-party repo being imported.
/// Returns its path, which doubles as the git URL.
fn create_upstream(world: &World, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = world.root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    world.git(&world.root, &["init", "-q", name]);
    write_upstream_files(world, &dir, files);
    dir
}

/// (Over)write files in an upstream repo and commit them.
fn write_upstream_files(world: &World, upstream: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let path = upstream.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    world.git(upstream, &["add", "--all"]);
    world.git(upstream, &["commit", "-q", "-m", "upstream change"]);
}

const ROOT_SKILL_MD: &str =
    "---\nname: cool-skill\ndescription: A skill from the internet\n---\n\n# cool-skill\n";

#[test]
fn import_vendors_a_root_layout_repo_registers_and_links_it() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "upstream-repo",
        &[("SKILL.md", ROOT_SKILL_MD), ("helper.py", "print('hi')\n")],
    );

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success()
        .stdout(contains("Imported 'cool-skill'"))
        .stdout(contains("skillsync push"));

    // Content is vendored into the repo, .git is not.
    let in_repo = world.repo.join("skills/cool-skill");
    assert!(in_repo.join("SKILL.md").is_file());
    assert!(in_repo.join("helper.py").is_file());
    assert!(
        !in_repo.join(".git").exists(),
        "the upstream .git directory must not be copied"
    );

    // Registered with the source URL recorded, and linked.
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("cool-skill"), "manifest: {manifest}");
    assert!(manifest.contains("auto_link: true"), "manifest: {manifest}");
    assert!(
        manifest.contains(&format!("source: {}", upstream.display())),
        "manifest: {manifest}"
    );
    assert!(world.is_linked("cool-skill"));

    // Push shares it with a second machine.
    world.skillsync(&["push"]).assert().success();
    let machine2 = world.clone_machine("machine2");
    assert!(machine2.join("skills/cool-skill/helper.py").is_file());
}

#[test]
fn import_name_falls_back_to_repo_name_without_frontmatter_name() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "nameless-skill",
        &[("SKILL.md", "---\ndescription: no name field\n---\n")],
    );

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();

    assert!(world.repo.join("skills/nameless-skill/SKILL.md").is_file());
}

#[test]
fn import_name_flag_overrides_everything() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);

    world
        .skillsync(&[
            "import",
            upstream.to_str().unwrap(),
            "--name",
            "renamed-skill",
        ])
        .assert()
        .success();

    assert!(world.repo.join("skills/renamed-skill/SKILL.md").is_file());
    assert!(!world.repo.join("skills/cool-skill").exists());
}

#[test]
fn import_with_invalid_derived_name_asks_for_a_name_flag() {
    let world = World::new();
    world.init();
    // Repo dir name with uppercase: invalid as a skill name.
    let upstream = create_upstream(
        &world,
        "MyUppercaseRepo",
        &[("SKILL.md", "---\ndescription: x\n---\n")],
    );

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("--name"));
}

#[test]
fn import_with_path_pulls_one_skill_out_of_a_collection() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "collection",
        &[
            (
                "skills/wanted-skill/SKILL.md",
                "---\nname: wanted-skill\ndescription: the one we want\n---\n",
            ),
            (
                "skills/other-skill/SKILL.md",
                "---\nname: other-skill\n---\n",
            ),
            ("README.md", "a collection of skills"),
        ],
    );

    world
        .skillsync(&[
            "import",
            upstream.to_str().unwrap(),
            "--path",
            "skills/wanted-skill",
        ])
        .assert()
        .success();

    assert!(world.repo.join("skills/wanted-skill/SKILL.md").is_file());
    assert!(!world.repo.join("skills/other-skill").exists());
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(
        manifest.contains("source_path: skills/wanted-skill"),
        "manifest: {manifest}"
    );
}

#[test]
fn import_with_a_deeply_nested_path_works() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "collection",
        &[(
            "skills/productivity/grill-me/SKILL.md",
            "---\nname: grill-me\ndescription: nested three levels deep\n---\n",
        )],
    );

    world
        .skillsync(&[
            "import",
            upstream.to_str().unwrap(),
            "--path",
            "skills/productivity/grill-me",
        ])
        .assert()
        .success();

    assert!(world.repo.join("skills/grill-me/SKILL.md").is_file());
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(
        manifest.contains("source_path: skills/productivity/grill-me"),
        "manifest: {manifest}"
    );
}

#[test]
fn import_suggestions_include_deeply_nested_skills() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "collection",
        &[(
            "skills/productivity/grill-me/SKILL.md",
            "---\nname: grill-me\n---\n",
        )],
    );

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("--path skills/productivity/grill-me"));
}

#[test]
fn update_uses_the_recorded_source_ref_branch() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);
    // A side branch with different content; the default branch keeps v1.
    world.git(&upstream, &["checkout", "-q", "-b", "stable"]);
    write_upstream_files(
        &world,
        &upstream,
        &[(
            "SKILL.md",
            "---\nname: cool-skill\ndescription: stable branch\n---\n",
        )],
    );
    world.git(&upstream, &["checkout", "-q", "main"]);

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();
    // Pin the import to the stable branch, as a web URL import would.
    let manifest_path = world.repo.join("manifest.yaml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap();
    std::fs::write(
        &manifest_path,
        manifest.replace("auto_link: true", "auto_link: true\n    source_ref: stable"),
    )
    .unwrap();
    world.skillsync(&["push"]).assert().success();

    world
        .skillsync(&["update", "cool-skill"])
        .assert()
        .success()
        .stdout(contains("Updated 'cool-skill'"));

    let skill_md = std::fs::read_to_string(world.repo.join("skills/cool-skill/SKILL.md")).unwrap();
    assert!(
        skill_md.contains("stable branch"),
        "update should fetch the pinned branch, got: {skill_md}"
    );
}

#[test]
fn import_without_skill_md_suggests_path_candidates() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(
        &world,
        "collection",
        &[
            ("skills/some-skill/SKILL.md", "---\nname: some-skill\n---\n"),
            ("README.md", "no skill at root"),
        ],
    );

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("no SKILL.md"))
        .stderr(contains("--path skills/some-skill"));
}

#[test]
fn import_refuses_existing_skill_names_and_bad_urls() {
    let world = World::new();
    world.init();
    world.skillsync(&["add", "cool-skill"]).assert().success();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);

    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("already exists"))
        .stderr(contains("skillsync update"));

    world
        .skillsync(&["import", "/no/such/repo"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("could not clone"));
}

#[test]
fn import_with_no_auto_link_registers_as_opt_in() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);

    world
        .skillsync(&["import", upstream.to_str().unwrap(), "--no-auto-link"])
        .assert()
        .success();

    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(
        manifest.contains("auto_link: false"),
        "manifest: {manifest}"
    );
}

#[test]
fn update_pulls_upstream_changes_into_the_vendored_skill() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);
    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();
    world.skillsync(&["push"]).assert().success();

    // Upstream evolves: a file changes, a new one appears.
    write_upstream_files(
        &world,
        &upstream,
        &[
            ("SKILL.md", "---\nname: cool-skill\ndescription: v2\n---\n"),
            ("new-helper.py", "print('new')\n"),
        ],
    );

    world
        .skillsync(&["update", "cool-skill"])
        .assert()
        .success()
        .stdout(contains("Updated 'cool-skill'"))
        .stdout(contains("skillsync push"));

    let skill_md = std::fs::read_to_string(world.repo.join("skills/cool-skill/SKILL.md")).unwrap();
    assert!(skill_md.contains("v2"));
    assert!(world.repo.join("skills/cool-skill/new-helper.py").is_file());
    assert!(world.is_linked("cool-skill"), "link must survive an update");
}

#[test]
fn update_reports_already_up_to_date_when_nothing_changed() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);
    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();
    world.skillsync(&["push"]).assert().success();

    world
        .skillsync(&["update", "cool-skill"])
        .assert()
        .success()
        .stdout(contains("already up to date"));
}

#[test]
fn update_refuses_when_the_skill_has_uncommitted_local_edits() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);
    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();
    world.skillsync(&["push"]).assert().success();

    std::fs::write(
        world.repo.join("skills/cool-skill/SKILL.md"),
        "local edit not yet pushed",
    )
    .unwrap();

    world
        .skillsync(&["update", "cool-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("uncommitted local changes"));

    // The local edit survives.
    let content = std::fs::read_to_string(world.repo.join("skills/cool-skill/SKILL.md")).unwrap();
    assert_eq!(content, "local edit not yet pushed");
}

#[test]
fn update_right_after_import_requires_a_push_first() {
    let world = World::new();
    world.init();
    let upstream = create_upstream(&world, "upstream-repo", &[("SKILL.md", ROOT_SKILL_MD)]);
    world
        .skillsync(&["import", upstream.to_str().unwrap()])
        .assert()
        .success();

    // The freshly imported skill is still uncommitted, and update cannot
    // tell it apart from local hand edits - it must refuse until pushed.
    world
        .skillsync(&["update", "cool-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("uncommitted local changes"))
        .stderr(contains("skillsync push"));
}

#[test]
fn update_refuses_skills_that_were_not_imported() {
    let world = World::new();
    world.init();
    world.skillsync(&["add", "home-grown"]).assert().success();

    world
        .skillsync(&["update", "home-grown"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("no `source`"));

    world
        .skillsync(&["update", "no-such-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("not in manifest.yaml"));
}
