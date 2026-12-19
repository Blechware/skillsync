//! Integration tests for OpenCode as a first-class target, alongside Claude.

mod common;

use std::path::{Path, PathBuf};

use common::World;
use predicates::prelude::*;
use predicates::str::contains;

const MANIFEST: &str = "version: 1
skills:
  auto-skill:
    auto_link: true
  opt-in-skill:
    auto_link: false
  other-opt-in:
    auto_link: false
";

fn config_value(world: &World) -> toml::Value {
    let text = std::fs::read_to_string(world.config_file()).unwrap();
    toml::from_str(&text).unwrap()
}

fn config_targets(world: &World) -> Vec<String> {
    config_value(world)["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

fn make_project(world: &World, name: &str) -> PathBuf {
    let project = world.root.join(name);
    std::fs::create_dir_all(&project).unwrap();
    world.git(&project, &["init", "-q"]);
    project
}

#[test]
fn init_with_opencode_target_links_auto_link_skills_into_both_dirs() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);

    world.init_with_targets(&["claude", "opencode"]);

    assert!(world.is_linked_in(&world.skills_dir, "auto-skill"));
    assert!(world.is_linked_in(&world.opencode_skills_dir, "auto-skill"));
    assert!(!world.is_linked_in(&world.skills_dir, "opt-in-skill"));
    assert!(!world.opencode_skills_dir.join("opt-in-skill").exists());

    // The symlink resolves to the repo content through the OpenCode dir too.
    let content = std::fs::read_to_string(
        world
            .opencode_skills_dir
            .join("auto-skill")
            .join("SKILL.md"),
    )
    .unwrap();
    assert!(content.contains("Description of auto-skill"));

    let config = config_value(&world);
    assert_eq!(
        config["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["claude", "opencode"]
    );
    assert_eq!(
        config["opencode_skills_dir"].as_str(),
        Some(world.opencode_skills_dir.to_str().unwrap())
    );
}

#[test]
fn init_without_opencode_target_leaves_opencode_dir_alone() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);

    // Pre-existing content in the OpenCode dir must be untouched when the
    // target is not enabled.
    let existing = world.opencode_skills_dir.join("auto-skill");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("SKILL.md"), "opencode local copy").unwrap();

    world.init();

    assert!(world.is_linked_in(&world.skills_dir, "auto-skill"));
    assert_eq!(
        std::fs::read_to_string(existing.join("SKILL.md")).unwrap(),
        "opencode local copy"
    );
    let entries: Vec<_> = std::fs::read_dir(&world.opencode_skills_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("auto-skill")]);
    assert_eq!(config_targets(&world), vec!["claude"]);
}

#[test]
fn init_with_only_opencode_target_manages_no_claude_links() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);

    world.init_with_targets(&["opencode"]);

    assert!(world.is_linked_in(&world.opencode_skills_dir, "auto-skill"));
    assert!(
        std::fs::symlink_metadata(world.link_path("auto-skill")).is_err(),
        "Claude skills dir must not get links when only OpenCode is enabled"
    );
    assert_eq!(config_targets(&world), vec!["opencode"]);
}

#[test]
fn reinit_without_flags_preserves_targets_profile_and_dir_overrides() {
    let world = World::new();
    world.seed_remote(
        "version: 1
skills:
  auto-skill:
    auto_link: true
profiles:
  work:
    include: []
",
        &["auto-skill"],
    );

    let claude_dir = world.root.join("custom-claude");
    let opencode_dir = world.root.join("custom-opencode");
    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
            "--profile",
            "work",
            "--target",
            "opencode",
            "--target",
            "claude",
            "--skills-dir",
            claude_dir.to_str().unwrap(),
            "--opencode-skills-dir",
            opencode_dir.to_str().unwrap(),
        ])
        .assert()
        .success();

    assert!(world.is_linked_in(&claude_dir, "auto-skill"));
    assert!(world.is_linked_in(&opencode_dir, "auto-skill"));

    // Re-run init with only the URL: everything from the config survives,
    // including the repo location, targets, profile, and dir overrides.
    world
        .skillsync(&["init", &world.remote_url()])
        .assert()
        .success();

    let config = config_value(&world);
    assert_eq!(config_targets(&world), vec!["claude", "opencode"]);
    assert_eq!(config["profile"].as_str(), Some("work"));
    assert_eq!(
        config["claude_skills_dir"].as_str(),
        Some(claude_dir.to_str().unwrap())
    );
    assert_eq!(
        config["opencode_skills_dir"].as_str(),
        Some(opencode_dir.to_str().unwrap())
    );
    assert_eq!(
        config["repo_path"].as_str(),
        Some(world.repo.to_str().unwrap())
    );
    assert!(world.is_linked_in(&claude_dir, "auto-skill"));
    assert!(world.is_linked_in(&opencode_dir, "auto-skill"));
}

#[test]
fn sync_links_new_skills_and_removes_deleted_ones_in_both_targets() {
    let world = World::new();
    world.seed_remote(
        "version: 1
skills:
  keep-skill:
    auto_link: true
  old-skill:
    auto_link: true
",
        &["keep-skill", "old-skill"],
    );
    world.init_with_targets(&["claude", "opencode"]);
    for dir in [&world.skills_dir, &world.opencode_skills_dir] {
        assert!(world.is_linked_in(dir, "keep-skill"));
        assert!(world.is_linked_in(dir, "old-skill"));
    }

    let machine2 = world.clone_machine("machine2");
    world.git(&machine2, &["rm", "-r", "skills/old-skill"]);
    world.write_skill(&machine2, "new-skill", "Added remotely");
    std::fs::write(
        machine2.join("manifest.yaml"),
        "version: 1
skills:
  keep-skill:
    auto_link: true
  new-skill:
    auto_link: true
",
    )
    .unwrap();
    world.commit_and_push(&machine2, "swap skills");

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("claude:"))
        .stdout(contains("opencode:"))
        .stdout(contains("linked:    new-skill"))
        .stdout(contains("removed:   old-skill"));

    for dir in [&world.skills_dir, &world.opencode_skills_dir] {
        assert!(world.is_linked_in(dir, "new-skill"));
        assert!(world.is_linked_in(dir, "keep-skill"));
        assert!(
            std::fs::symlink_metadata(dir.join("old-skill")).is_err(),
            "old-skill link should be removed from {}",
            dir.display()
        );
    }
}

#[test]
fn sync_reports_unmanaged_opencode_entries_without_touching_them() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init_with_targets(&["claude", "opencode"]);

    let unmanaged = world.opencode_skills_dir.join("hand-rolled");
    std::fs::create_dir_all(&unmanaged).unwrap();
    std::fs::write(unmanaged.join("SKILL.md"), "my own opencode skill").unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("opencode:"))
        .stdout(contains("unmanaged: hand-rolled"));

    assert_eq!(
        std::fs::read_to_string(unmanaged.join("SKILL.md")).unwrap(),
        "my own opencode skill"
    );
    assert!(!world.skills_dir.join("hand-rolled").exists());
}

#[test]
fn sync_refuses_to_clobber_an_unmanaged_opencode_skill_with_the_same_name() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init_with_targets(&["claude", "opencode"]);

    // Replace the managed OpenCode symlink with the user's own directory.
    let occupied = world.opencode_skills_dir.join("auto-skill");
    std::fs::remove_file(&occupied).unwrap();
    std::fs::create_dir_all(&occupied).unwrap();
    std::fs::write(occupied.join("SKILL.md"), "user's own version").unwrap();

    world
        .skillsync(&["sync"])
        .assert()
        .success()
        .stdout(contains("warning: opencode:"))
        .stdout(contains("not managed by skillsync"))
        .stdout(contains("unmanaged: auto-skill"));

    assert!(
        !std::fs::symlink_metadata(&occupied)
            .unwrap()
            .file_type()
            .is_symlink(),
        "unmanaged directory must stay a directory"
    );
    assert_eq!(
        std::fs::read_to_string(occupied.join("SKILL.md")).unwrap(),
        "user's own version"
    );
    assert!(world.is_linked_in(&world.skills_dir, "auto-skill"));
}

#[test]
fn link_defaults_to_all_enabled_targets_and_target_flag_narrows_it() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill", "other-opt-in"]);
    world.init_with_targets(&["claude", "opencode"]);

    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .success();
    assert!(world.is_linked_in(&world.skills_dir, "opt-in-skill"));
    assert!(world.is_linked_in(&world.opencode_skills_dir, "opt-in-skill"));

    world
        .skillsync(&["link", "other-opt-in", "--target", "opencode"])
        .assert()
        .success();
    assert!(!world.is_linked_in(&world.skills_dir, "other-opt-in"));
    assert!(world.is_linked_in(&world.opencode_skills_dir, "other-opt-in"));
}

#[test]
fn link_is_all_or_nothing_when_one_target_is_blocked() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);

    let blocked = world.opencode_skills_dir.join("opt-in-skill");
    std::fs::create_dir_all(&blocked).unwrap();
    std::fs::write(blocked.join("SKILL.md"), "user content").unwrap();

    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("opencode"))
        .stderr(contains("not managed by skillsync"))
        .stderr(contains(blocked.to_str().unwrap()));

    assert!(
        std::fs::symlink_metadata(world.link_path("opt-in-skill")).is_err(),
        "the unblocked Claude target must not be linked when OpenCode is blocked"
    );
    assert_eq!(
        std::fs::read_to_string(blocked.join("SKILL.md")).unwrap(),
        "user content"
    );
}

#[test]
fn unlink_removes_managed_links_in_each_selected_target_only() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);
    world
        .skillsync(&["link", "opt-in-skill"])
        .assert()
        .success();

    world
        .skillsync(&["unlink", "opt-in-skill", "--target", "opencode"])
        .assert()
        .success();
    assert!(world.is_linked_in(&world.skills_dir, "opt-in-skill"));
    assert!(std::fs::symlink_metadata(world.opencode_skills_dir.join("opt-in-skill")).is_err());

    // Default (no --target) unlinks every enabled target.
    world
        .skillsync(&["link", "opt-in-skill", "--target", "opencode"])
        .assert()
        .success();
    world
        .skillsync(&["unlink", "opt-in-skill"])
        .assert()
        .success();
    assert!(std::fs::symlink_metadata(world.link_path("opt-in-skill")).is_err());
    assert!(std::fs::symlink_metadata(world.opencode_skills_dir.join("opt-in-skill")).is_err());
    assert!(world.repo.join("skills/opt-in-skill/SKILL.md").is_file());
}

#[test]
fn link_rejects_a_target_that_is_not_enabled() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);
    world.init(); // Claude only.

    world
        .skillsync(&["link", "opt-in-skill", "--target", "opencode"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("opencode"))
        .stderr(contains("not enabled"))
        .stderr(contains("claude"));

    assert!(!world.opencode_skills_dir.join("opt-in-skill").exists());
    assert!(std::fs::symlink_metadata(world.link_path("opt-in-skill")).is_err());
}

#[test]
fn project_link_opencode_creates_dot_opencode_skills_and_gitignore_entry() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["opt-in-skill"]);
    world.init_with_targets(&["opencode"]);
    let project = make_project(&world, "project");

    world
        .skillsync(&[
            "link",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("Linked"))
        .stdout(contains(".gitignore"));

    let project_skills = project.join(".opencode").join("skills");
    assert!(world.is_linked_in(&project_skills, "opt-in-skill"));
    let content =
        std::fs::read_to_string(project_skills.join("opt-in-skill").join("SKILL.md")).unwrap();
    assert!(content.contains("Description of opt-in-skill"));

    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert!(
        gitignore.contains(".opencode/skills/opt-in-skill"),
        "gitignore was: {gitignore}"
    );
    assert!(
        !gitignore.contains(".claude/skills/opt-in-skill"),
        "gitignore was: {gitignore}"
    );

    // Commit the .gitignore itself, then git must see a clean tree: the
    // OpenCode symlink is ignored.
    world.git(&project, &["add", ".gitignore"]);
    world.git(&project, &["commit", "-q", "-m", "ignore skill links"]);
    let status = world.git(&project, &["status", "--porcelain"]);
    assert_eq!(status, "", "linked skill must be gitignored");
}

#[test]
fn project_link_with_both_targets_writes_both_links_and_both_gitignore_lines() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);
    let project = make_project(&world, "project");

    world
        .skillsync(&[
            "link",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success();

    assert!(world.is_linked_in(&project.join(".claude").join("skills"), "opt-in-skill"));
    assert!(world.is_linked_in(&project.join(".opencode").join("skills"), "opt-in-skill"));
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert_eq!(gitignore.matches(".claude/skills/opt-in-skill").count(), 1);
    assert_eq!(
        gitignore.matches(".opencode/skills/opt-in-skill").count(),
        1
    );

    // Linking again is idempotent for links and both gitignore lines.
    world
        .skillsync(&[
            "link",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("already linked"));
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert_eq!(gitignore.matches(".claude/skills/opt-in-skill").count(), 1);
    assert_eq!(
        gitignore.matches(".opencode/skills/opt-in-skill").count(),
        1
    );
}

#[test]
fn project_link_is_all_or_nothing_when_one_target_is_blocked() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);
    let project = make_project(&world, "project");
    let blocked = project
        .join(".opencode")
        .join("skills")
        .join("opt-in-skill");
    std::fs::create_dir_all(&blocked).unwrap();

    world
        .skillsync(&[
            "link",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("opencode"))
        .stderr(contains("not managed by skillsync"));

    assert!(std::fs::symlink_metadata(project.join(".claude/skills/opt-in-skill")).is_err());
    assert!(blocked.is_dir());
    assert!(!project.join(".gitignore").exists());
}

#[test]
fn project_unlink_removes_only_the_selected_targets_link_and_gitignore_line() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);
    let project = make_project(&world, "project");
    std::fs::write(project.join(".gitignore"), "node_modules\n").unwrap();

    world
        .skillsync(&[
            "link",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
        ])
        .assert()
        .success();
    world
        .skillsync(&[
            "unlink",
            "opt-in-skill",
            "--project",
            project.to_str().unwrap(),
            "--target",
            "opencode",
        ])
        .assert()
        .success()
        .stdout(contains("Unlinked"));

    assert!(std::fs::symlink_metadata(project.join(".opencode/skills/opt-in-skill")).is_err());
    assert!(world.is_linked_in(&project.join(".claude").join("skills"), "opt-in-skill"));
    let gitignore = std::fs::read_to_string(project.join(".gitignore")).unwrap();
    assert!(
        gitignore.contains(".claude/skills/opt-in-skill"),
        "{gitignore}"
    );
    assert!(
        !gitignore.contains(".opencode/skills/opt-in-skill"),
        "{gitignore}"
    );
    assert!(gitignore.contains("node_modules"), "{gitignore}");
}

#[test]
fn status_shows_each_target_and_per_target_link_state() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);

    let blocked = world.opencode_skills_dir.join("opt-in-skill");
    std::fs::create_dir_all(&blocked).unwrap();

    world
        .skillsync(&["status"])
        .assert()
        .success()
        .stdout(contains("targets:"))
        .stdout(contains(world.skills_dir.to_str().unwrap()))
        .stdout(contains(world.opencode_skills_dir.to_str().unwrap()))
        .stdout(contains("claude:linked opencode:linked"))
        .stdout(contains(
            "claude:not linked opencode:blocked (unmanaged entry in the way)",
        ))
        .stdout(contains("unmanaged entries in"))
        .stdout(contains(world.opencode_skills_dir.to_str().unwrap()))
        .stdout(contains("opt-in-skill"));
}

#[test]
fn list_reports_opencode_link_state() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill"]);
    world.init_with_targets(&["claude", "opencode"]);

    world
        .skillsync(&["list"])
        .assert()
        .success()
        .stdout(contains("claude:linked opencode:linked"))
        .stdout(contains("claude:not linked opencode:not linked"))
        .stdout(contains("Description of auto-skill"))
        .stdout(contains("Description of opt-in-skill"));
}

#[test]
fn adopt_from_opencode_skills_dir_leaves_a_managed_symlink() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init_with_targets(&["opencode"]);

    let original = world.opencode_skills_dir.join("local-skill");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(
        original.join("SKILL.md"),
        "---\nname: local-skill\ndescription: opencode local skill\n---\n",
    )
    .unwrap();

    world
        .skillsync(&["adopt", original.to_str().unwrap(), "--register"])
        .assert()
        .success()
        .stdout(contains("skillsync push"));

    assert!(world.repo.join("skills/local-skill/SKILL.md").is_file());
    assert!(
        std::fs::symlink_metadata(&original)
            .unwrap()
            .file_type()
            .is_symlink(),
        "original location should become a symlink"
    );
    let through_link = std::fs::read_to_string(original.join("SKILL.md")).unwrap();
    assert!(through_link.contains("opencode local skill"));
    assert!(world.is_linked_in(&world.opencode_skills_dir, "local-skill"));
    let manifest = std::fs::read_to_string(world.repo.join("manifest.yaml")).unwrap();
    assert!(manifest.contains("local-skill"), "manifest: {manifest}");
}

#[test]
fn config_unknown_target_fails_with_helpful_message() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init();
    world.set_config_targets(&["claude", "nope"]);

    world
        .skillsync(&["status"])
        .assert()
        .failure()
        .code(1)
        .stderr(contains("unknown target 'nope'"))
        .stderr(contains("claude, opencode"))
        .stderr(contains("config"));
}

#[test]
fn enabling_opencode_target_in_existing_config_links_auto_skills_on_sync() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init();
    assert!(!world.opencode_skills_dir.join("auto-skill").exists());

    world.enable_opencode_target();
    world.skillsync(&["sync"]).assert().success();

    assert!(world.is_linked_in(&world.skills_dir, "auto-skill"));
    assert!(world.is_linked_in(&world.opencode_skills_dir, "auto-skill"));
}

#[test]
fn disabling_opencode_target_leaves_existing_links_but_stops_reconciling_them() {
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill"]);
    world.init_with_targets(&["claude", "opencode"]);
    assert!(world.is_linked_in(&world.opencode_skills_dir, "auto-skill"));

    world.set_config_targets(&["claude"]);

    // A skill added remotely is linked into Claude only; the OpenCode dir is
    // no longer reconciled, but its existing link stays on disk.
    let machine2 = world.clone_machine("machine2");
    world.write_skill(&machine2, "new-skill", "Added remotely");
    std::fs::write(
        machine2.join("manifest.yaml"),
        "version: 1
skills:
  auto-skill:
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
        .stdout(contains("claude:"))
        .stdout(contains("opencode:").not());

    assert!(world.is_linked_in(&world.skills_dir, "new-skill"));
    assert!(!world.opencode_skills_dir.join("new-skill").exists());
    assert!(world.is_linked_in(&world.opencode_skills_dir, "auto-skill"));
}

#[test]
fn opencode_dir_flag_and_env_override_config_and_defaults() {
    // XDG default: $XDG_CONFIG_HOME/opencode/skills when XDG_CONFIG_HOME is set.
    let xdg_world = World::new();
    xdg_world.seed_remote(MANIFEST, &["auto-skill"]);
    let xdg = xdg_world.root.join("xdg-config");
    xdg_world
        .skillsync(&[
            "init",
            &xdg_world.remote_url(),
            "--path",
            xdg_world.repo.to_str().unwrap(),
            "--target",
            "claude",
            "--target",
            "opencode",
        ])
        .env("XDG_CONFIG_HOME", &xdg)
        .assert()
        .success();
    let xdg_opencode_dir = xdg.join("opencode").join("skills");
    assert!(xdg_world.is_linked_in(&xdg_opencode_dir, "auto-skill"));
    assert!(!xdg_world.opencode_skills_dir.join("auto-skill").exists());
    let xdg_config: toml::Value = toml::from_str(
        &std::fs::read_to_string(xdg.join("skillsync").join("config.toml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        xdg_config["opencode_skills_dir"].as_str(),
        Some(xdg_opencode_dir.to_str().unwrap())
    );

    // Precedence: env overrides the config file, flag overrides env, and the
    // config file wins over the default when neither is given.
    let world = World::new();
    world.seed_remote(MANIFEST, &["auto-skill", "opt-in-skill", "other-opt-in"]);
    let file_dir = world.root.join("file-opencode");
    let env_dir = world.root.join("env-opencode");
    let flag_dir = world.root.join("flag-opencode");
    world
        .skillsync(&[
            "init",
            &world.remote_url(),
            "--path",
            world.repo.to_str().unwrap(),
            "--target",
            "claude",
            "--target",
            "opencode",
            "--opencode-skills-dir",
            file_dir.to_str().unwrap(),
        ])
        .assert()
        .success();
    assert!(world.is_linked_in(&file_dir, "auto-skill"));
    let config = config_value(&world);
    assert_eq!(
        config["opencode_skills_dir"].as_str(),
        Some(file_dir.to_str().unwrap())
    );

    // Env beats config file.
    world
        .skillsync(&["link", "opt-in-skill", "--target", "opencode"])
        .env("SKILLSYNC_OPENCODE_SKILLS_DIR", &env_dir)
        .assert()
        .success();
    assert!(world.is_linked_in(&env_dir, "opt-in-skill"));
    assert!(!world.is_linked_in(&file_dir, "opt-in-skill"));

    // Flag beats env.
    world
        .skillsync(&[
            "link",
            "other-opt-in",
            "--target",
            "opencode",
            "--opencode-skills-dir",
            flag_dir.to_str().unwrap(),
        ])
        .env("SKILLSYNC_OPENCODE_SKILLS_DIR", &env_dir)
        .assert()
        .success();
    assert!(world.is_linked_in(&flag_dir, "other-opt-in"));
    assert!(!world.is_linked_in(&env_dir, "other-opt-in"));

    // Config file is used when neither flag nor env is set.
    world
        .skillsync(&["link", "auto-skill", "--target", "opencode"])
        .assert()
        .success()
        .stdout(contains("already linked"));
    assert!(!world.opencode_skills_dir.join("auto-skill").exists());

    // Helper check that opencode-default path stays untouched in this world.
    assert_path_unused(&world.opencode_skills_dir);
}

fn assert_path_unused(path: &Path) {
    assert!(
        !path.exists(),
        "{} should not have been created",
        path.display()
    );
}
