# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Conventions

- **The owner is not a Rust developer.** Correctness must be demonstrated by
  `cargo test`, not by code review. Never trade test readability for clever
  code; explain structural changes in plain language (and keep
  ARCHITECTURE.md in sync).
- **Integration tests are the priority.** New or changed command behavior
  needs a test in `tests/` that drives the real binary through the `World`
  harness (`tests/common/mod.rs`). Test names are full sentences describing
  the behavior, e.g. `sync_refuses_when_working_tree_is_dirty`.
- **Work iteratively.** Implement one command/change at a time and run
  `cargo test` before moving on. Before finishing: `cargo fmt`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test` — all clean.
- **No `unsafe`. Keep dependencies minimal.** Shell out to the `git` binary
  via `src/git.rs` (`GitRepo`); do not introduce libgit2 bindings.
- **Never touch unmanaged entries.** Anything in the Claude skills dir that
  is not a symlink into the repo's `skills/` is reported, never created,
  modified, or deleted. This rule lives in `src/linker.rs` and is
  non-negotiable.
- **Every failure is a `UserError` with a next step.** Refusals (dirty tree,
  diverged history, collisions) use `user_bail!` and must name the problem
  and the command that fixes it. Exit codes: 0 success, 1 user-correctable,
  2 unexpected.
- **Symlinks only, never copy skill content.** v1 targets Linux/macOS.
- The project-link feature (`link <skill> --project [path]`) is implemented
  in `src/project_link.rs` (originally a v1 design stub): it links into a
  project's `.claude/skills/` or `.opencode/skills/` and keeps the project's
  `.gitignore` in sync, idempotently. Tests live in `tests/project_link_test.rs`.
- Multi-target support (Claude Code + OpenCode) lives in `src/config.rs`
  (`Harness`, `TargetSettings`, `Settings::targets`/`selected_targets()`,
  `resolve_init`). Commands loop over enabled targets; `src/linker.rs` stays
  target-agnostic. OpenCode integration tests live in
  `tests/opencode_test.rs`; unit tests are in `src/config.rs` and
  `src/project_link.rs`.

## Original specification

The project was built from this prompt; treat it as the requirements
document.

---

# Claude Code Prompt: `skillsync` — a Rust CLI to sync Claude Code skills across devices

## Context

I use Claude Code on multiple machines. Skills live in `~/.claude/skills/` (personal/global) and optionally in `<project>/.claude/skills/` (project-specific). I want a single git repository to be the source of truth for my personal skills, with symlinks making them available locally. Editing a skill on any machine edits the repo working tree directly; a push/pull cycle propagates changes.

**Important: I am not a Rust developer.** I cannot meaningfully review the source code. The project must therefore have a thorough, readable test suite (especially integration tests) so that correctness is demonstrated by `cargo test`, not by code review. Prioritize clear test names and assertions over clever code.

## Core model

- `~/.claude-skills/` is a git clone of my skills repo (path configurable, this is the default).
- Repo layout:
  ```
  skills/
    <skill-name>/
      SKILL.md
      ...arbitrary files...
  manifest.yaml
  ```
- Each linked skill is a **symlink**: `~/.claude/skills/<name>` → `~/.claude-skills/skills/<name>`.
- The CLI never copies skill content; symlinks only (v1 targets Linux/macOS).

## Manifest format (`manifest.yaml` in the repo root)

```yaml
version: 1
skills:
  pdf-tricks:
    auto_link: true          # linked globally by `sync` on every machine
  laravel-conventions:
    auto_link: false         # opt-in via `skillsync link`
profiles:                    # optional; a machine sets its profile in local config
  work:
    include: [laravel-conventions]
  home:
    exclude: [work-only-skill]
```

- A skill directory present in `skills/` but missing from the manifest: treat as `auto_link: false` and print a warning suggesting `skillsync adopt --register` or manual manifest edit.
- Profiles modify the auto-link set: `include` adds opt-in skills, `exclude` removes auto-link skills. Machine-local config (see below) selects the active profile.

## Local config

Store machine-local state in `~/.config/skillsync/config.toml`:
```toml
repo_path = "/home/user/.claude-skills"
claude_skills_dir = "/home/user/.claude/skills"
profile = "work"   # optional
```
Created by `init`. All paths overridable via flags and env vars (`SKILLSYNC_REPO`, `SKILLSYNC_SKILLS_DIR`) — env override matters for tests.

## Commands (v1 scope)

### `skillsync init <git-url> [--path <dir>] [--profile <name>]`
- Clone the repo to the path (default `~/.claude-skills`), write local config, then run the equivalent of `sync`.
- If the URL points to an empty repo, scaffold `skills/` and a starter `manifest.yaml`, commit and push it.
- Fail with a clear message if the target dir exists and is not the expected repo.

### `skillsync sync`
- **Refuse to run if the repo working tree has uncommitted changes or untracked files under `skills/` or `manifest.yaml`.** Print exactly what is dirty and tell the user to run `skillsync push` (or discard) first. Do NOT stash automatically.
- Otherwise: `git pull --ff-only` (refuse with guidance on non-fast-forward), then reconcile symlinks:
  - create missing links for the effective auto-link set (manifest + profile)
  - remove symlinks in `~/.claude/skills/` that point into the repo but whose target skill no longer exists (broken links)
  - never touch entries in `~/.claude/skills/` that are real directories/files or symlinks pointing elsewhere — list them in output as "unmanaged"
- Print a summary: linked / removed / unchanged / unmanaged.

### `skillsync push [-m <message>]`
- Stage everything under `skills/` and `manifest.yaml`, commit (default message: `skillsync: update <changed skill names>`), pull `--ff-only --rebase=false` first if behind, then push.
- If pull would conflict, abort cleanly and explain (no half-done state).

### `skillsync add <name>`
- Scaffold `skills/<name>/SKILL.md` in the repo with a minimal frontmatter template (name + description placeholder), register it in the manifest (`auto_link: true` by default, `--no-auto-link` flag), link it, and remind the user to `skillsync push`.
- Validate the name: lowercase, alphanumeric + hyphens.

### `skillsync adopt <path> [--register]`
- Move an existing skill directory (e.g. from `~/.claude/skills/foo` as a real directory) into the repo's `skills/`, leave a symlink behind in its original location, optionally register it in the manifest with `auto_link: true`.
- Refuse if a skill with that name already exists in the repo.

### `skillsync link <skill>`
- Symlink an opt-in skill into `~/.claude/skills/`. Refuse if the name in the target dir is occupied by a non-managed entry.

### `skillsync unlink <skill>`
- Remove the symlink (only if it is a managed symlink into the repo).

### `skillsync status`
- Show: repo path, active profile, git state (clean/dirty files, ahead/behind counts), link table (skill → linked? managed? broken?), unmanaged entries in the skills dir.

### `skillsync list`
- All skills in the repo with auto-link flag, linked state, and first line of the SKILL.md description.

## Stretch goal (design for it, do not implement in v1)

`skillsync link <skill> --project [path]`: symlink a shared skill into `<project>/.claude/skills/` and append the link path to the project's `.gitignore` (idempotently). Leave a clearly marked module stub / TODO and note the design in the README, but keep it out of v1 scope and tests.

## Technical requirements

- Rust, latest stable. Use `clap` (derive) for the CLI, `serde` + `serde_yaml` for the manifest, `toml` for config, `anyhow`/`thiserror` for errors.
- Git operations: shell out to the `git` binary (simpler and more robust than libgit2 bindings for this use case). Wrap in a small `GitRepo` abstraction so tests can target it.
- Every failure mode must produce a human-friendly message with a suggested next command. Exit codes: 0 success, 1 user-correctable error (dirty tree, conflicts), 2 unexpected error.
- No `unsafe`. Keep dependencies minimal.

## Testing requirements (critical)

- **Integration tests are the priority.** Use `assert_cmd` + `tempfile`. Each test creates a real temp "remote" (bare git repo) and temp HOME-like dirs, sets `SKILLSYNC_*` env vars, and drives the actual binary.
- Required integration scenarios at minimum:
  1. `init` against an empty bare repo scaffolds and pushes structure
  2. `init` against a populated repo links all auto-link skills
  3. `sync` refuses when working tree is dirty (assert exit code 1 and message content)
  4. `sync` picks up a skill added by a "second machine" (simulate by committing to the bare remote from another clone)
  5. `sync` removes the symlink for a skill deleted remotely
  6. `sync` leaves unmanaged real directories untouched and reports them
  7. `push` commits and pushes local edits; second clone sees them after pull
  8. `push` aborts cleanly on divergent histories
  9. `add` scaffolds, registers in manifest, links
  10. `adopt` moves a real directory into the repo and leaves a working symlink
  11. profile include/exclude changes the effective auto-link set
  12. `link`/`unlink` refuse to clobber non-managed entries
- Unit tests for manifest parsing (including unknown skills warning case) and config precedence (flag > env > file).
- Add a GitHub Actions workflow running `cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test` on Linux and macOS.

## Deliverables

1. Complete cargo project with the structure above
2. The full test suite, all passing
3. `README.md`: install instructions (`cargo install --path .`), command reference, the symlink/repo mental model, and the stretch-goal design note
4. A short `ARCHITECTURE.md` explaining module layout in plain language for a non-Rust reader

Work iteratively: set up the project skeleton and CI first, then implement commands one at a time with their tests, running `cargo test` after each. Do not move to the next command until tests for the current one pass.
