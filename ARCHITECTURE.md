# Architecture

A plain-language tour of the code for readers who don't write Rust. The
short version: **the test suite is the spec.** If you change something and
`cargo test` still passes, the documented behavior still holds.

## How a command runs

1. `src/main.rs` defines the command-line interface (every subcommand and
   flag) and dispatches to one function per command. It also turns errors
   into exit codes: errors marked as "user errors" print a friendly message
   and exit 1; anything unexpected exits 2.
2. `src/config.rs` figures out where things are: it reads
   `~/.config/skillsync/config.toml` and applies overrides, with the rule
   *flag beats environment variable beats config file beats default*. The
   precedence logic is a tiny pure function (`resolve_path`) so it can be
   unit-tested directly. It also owns the **target model**: `Harness`
   (`claude`, `opencode`), `TargetSettings` (one harness plus its resolved
   skills directory), and `Settings.targets` (only the enabled targets).
   An absent `targets` key in old configs defaults to `["claude"]`; names
   are validated, deduplicated, and ordered canonically (`claude`,
   `opencode`). `Settings::selected_targets()` turns an empty `--target`
   list into "all enabled targets" and rejects unknown or disabled targets
   with a user error. OpenCode's default directory is
   `$XDG_CONFIG_HOME/opencode/skills`, falling back to
   `~/.config/opencode/skills`. `resolve_init` also preserves omitted
   config values when `init` is re-run.
3. The command function does its work using the three "engine" modules
   below, printing a summary as it goes. Commands that touch links loop
   over the relevant `TargetSettings`; `init` and `sync` reconcile every
   enabled target, printing one labeled summary block per target.

## The engine modules

- **`src/git.rs`** — a small wrapper (`GitRepo`) around the system `git`
  binary. Every git operation skillsync performs (clone, status, add,
  commit, pull `--ff-only`, push, ahead/behind counts) is one short method
  here. We shell out instead of using a git library because the system git
  already handles SSH keys, credentials, and user config correctly.
- **`src/manifest.rs`** — reads and writes `manifest.yaml` and computes the
  *effective auto-link set*: all `auto_link: true` skills, plus the active
  profile's `include` list, minus its `exclude` list. Also validates skill
  names and finds skill directories missing from the manifest.
- **`src/fsutil.rs`** and **`src/skillmd.rs`** — tiny shared helpers: a
  recursive directory copy (with a top-level `.git` exclusion for
  imports) and a reader for `SKILL.md` frontmatter fields.
- **`src/linker.rs`** — everything about symlinks. It is deliberately
  target-agnostic: callers pass whichever target skills directory they are
  reconciling. Its central idea is classifying each entry in a target
  skills directory (for example `~/.claude/skills/` or
  `~/.config/opencode/skills/`) as one of three things: `Missing` (nothing
  there), `Managed` (a symlink into the repo, possibly broken), or
  `Unmanaged` (a real directory/file or a symlink pointing elsewhere). The
  hard rule, enforced here in one place: **unmanaged entries are never
  created, changed, or removed.** `reconcile()` is the sync algorithm —
  link what should be linked, remove broken managed links, report the
  rest.

## The commands

One file per subcommand in `src/commands/`:

| File | Command | In one sentence |
|---|---|---|
| `init.rs` | `init` | Resolve/preserve config (including `--target`), clone or reuse the repo, scaffold if empty, write config, reconcile every enabled target. |
| `sync.rs` | `sync` | Refuse if the repo is dirty; otherwise pull fast-forward-only and run `reconcile()` for each enabled target. |
| `push.rs` | `push` | Stage `skills/` + `manifest.yaml`, commit, fast-forward from the remote, push; abort cleanly if histories diverged. |
| `add.rs` | `add` | Validate the name, scaffold `SKILL.md`, register in the manifest, link. |
| `import.rs` | `import` | Shallow-clone a URL, vendor the skill into `skills/` (no `.git`), record the source in the manifest, link. |
| `update.rs` | `update` | Re-fetch an imported skill from its recorded source URL and replace the vendored copy (refusing over local edits). |
| `adopt.rs` | `adopt` | Move a real directory into the repo, leave a symlink behind, optionally register it. |
| `link.rs` | `link` / `unlink` | Preflight every selected target (all enabled by default, or `--target`), then create/remove managed symlinks, refusing to clobber unmanaged entries. |
| `../project_link.rs` | `link` / `unlink` `--project` | Same, but into a project's `.claude/skills/` and/or `.opencode/skills/`, plus per-target idempotent `.gitignore` handling. |
| `status.rs` | `status` | Read-only report: repo, targets (name + dir), git state, per-target link states, unmanaged entries per target. |
| `list.rs` | `list` | Read-only table of skills with per-target link state and description's first line. |

`src/project_link.rs` implements the `--project` variant of `link` and
`unlink`: each harness contributes its project directory (`Harness::project_dir()`:
`.claude/skills` or `.opencode/skills`), it resolves the project root by
walking up to the nearest `.git`, preflights all selected targets before
changing anything, reuses the linker's classify/create rules, and keeps
each target's `.gitignore` line in sync (the link is machine-specific, so
it must never be committed to the project).

Commands `add` and `import` link newly created skills into all enabled
targets by calling the same `link` module with an empty target request.
`adopt` moves a directory from wherever it lives (including an OpenCode
skills directory) into the repo and leaves a symlink behind.

## The tests (start here)

- **Unit tests** live next to the code they test (bottom of `config.rs`,
  `manifest.rs`, `linker.rs`, …). They cover parsing, the precedence rule,
  target parsing/order/defaults (including XDG and OpenCode directory
  precedence), profile include/exclude, name validation, and symlink
  classification.
- **Integration tests** live in `tests/`, one file per command. Each test
  builds a disposable world in a temp directory — a bare git repository
  acting as "GitHub", a fake `$HOME` with its own git identity and config —
  and runs the **real compiled binary** against it. Other machines are
  simulated with extra clones of the bare remote. Nothing touches your real
  home directory or the network.
- `tests/common/mod.rs` is the shared harness (`World`) that builds that
  temp world (including `opencode_skills_dir`, `init_with_targets`,
  `is_linked_in`, and config target helpers); reading it first makes every
  test file legible.
- `tests/opencode_test.rs` is the multi-target spec: init/sync/link/unlink/
  status/list/project-link and precedence/disable behaviour for OpenCode,
  while the original tests stay untouched as the Claude-only compatibility
  guarantee.

Test names are sentences (`sync_refuses_when_working_tree_is_dirty`,
`push_aborts_cleanly_on_divergent_histories`); running
`cargo test -- --list` is effectively a behavior checklist.

## Error philosophy

`src/errors.rs` defines `UserError`, raised via the `user_bail!` macro.
Every refusal (dirty tree, diverged history, name collision, unmanaged
entry in the way) is a `UserError` whose message names the problem *and*
the next command to run. Exit codes: 0 success, 1 user-fixable, 2 bug.
