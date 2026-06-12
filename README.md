# skillsync

Sync your personal [Claude Code](https://claude.com/claude-code) skills across machines with a single git repository as the source of truth.

## The mental model

```
  GitHub / any git remote
  ┌─────────────────────────┐
  │  your skills repo       │
  │    skills/              │
  │      pdf-tricks/        │
  │      laravel-.../       │
  │    manifest.yaml        │
  └───────────┬─────────────┘
              │  git clone / pull / push  (skillsync init / sync / push)
              ▼
  ~/.claude-skills/                        ← a normal git clone
    skills/
      pdf-tricks/SKILL.md
      laravel-conventions/SKILL.md
    manifest.yaml
              ▲
              │  symlinks (never copies)
  ~/.claude/skills/
    pdf-tricks         → ~/.claude-skills/skills/pdf-tricks
    laravel-conventions→ ~/.claude-skills/skills/laravel-conventions
    my-private-skill/  ← a real directory: skillsync never touches it
```

- **The repo is the source of truth.** Every linked skill in `~/.claude/skills/` is a symlink into the repo's working tree. Editing a skill (by hand or by Claude) edits the repo directly; `skillsync push` publishes it, `skillsync sync` on another machine picks it up.
- **Symlinks only, never copies.** There is exactly one copy of each skill per machine, so nothing can drift. (v1 targets Linux and macOS.)
- **Unmanaged entries are sacred.** Anything in `~/.claude/skills/` that is a real directory, a regular file, or a symlink pointing somewhere else is reported as "unmanaged" and never created, modified, or deleted by skillsync.

### manifest.yaml

The manifest, in the repo root, decides what gets linked where:

```yaml
version: 1
skills:
  pdf-tricks:
    auto_link: true     # linked on every machine by `sync`
  laravel-conventions:
    auto_link: false    # opt-in: link it explicitly with `skillsync link`
profiles:               # optional per-machine adjustments
  work:
    include: [laravel-conventions]   # adds opt-in skills to the auto set
  home:
    exclude: [work-only-skill]       # removes auto-link skills from the set
```

A machine activates a profile in its local config (or with `skillsync init --profile work`). A skill directory that exists in `skills/` but is missing from the manifest is treated as `auto_link: false` and triggers a warning.

### Local config

`init` writes `~/.config/skillsync/config.toml`:

```toml
repo_path = "/home/you/.claude-skills"
claude_skills_dir = "/home/you/.claude/skills"
profile = "work"   # optional
```

Paths can be overridden per invocation; precedence is **flag > environment variable > config file > default**:

| Setting | Flag | Env var | Default |
|---|---|---|---|
| repo path | `--repo` (or `init --path`) | `SKILLSYNC_REPO` | `~/.claude-skills` |
| Claude skills dir | `--skills-dir` | `SKILLSYNC_SKILLS_DIR` | `~/.claude/skills` |

## Install

Requires a Rust toolchain (https://rustup.rs) and `git` on your PATH.

```sh
# from a clone of this repo
cargo install --path .

# or straight from GitHub, no clone needed
cargo install --git https://github.com/Blechware/skillsync
```

`cargo install` puts the binary in `~/.cargo/bin`. The rustup installer
normally adds that directory to your PATH for new shells; if `skillsync`
is not found, add it yourself:

```sh
# bash / zsh — add to ~/.bashrc or ~/.zshrc
export PATH="$HOME/.cargo/bin:$PATH"

# fish
fish_add_path ~/.cargo/bin
```

Then open a new shell (or `source ~/.cargo/env`) and check with
`skillsync --version`.

## Setting up another machine

The skills repo only has to be bootstrapped once (the first `init` against
an empty repo does that). Every machine after that is three steps:

```sh
# 1. install rust if the machine doesn't have it
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 2. install skillsync
cargo install --git https://github.com/Blechware/skillsync

# 3. clone your skills repo and link everything
skillsync init git@github.com:Blechware/claude-skills.git
```

`init` clones the repo to `~/.claude-skills`, writes the local config, and
symlinks every `auto_link: true` skill into `~/.claude/skills/` — Claude
Code picks them up immediately. If this machine should use a profile from
the manifest, pass it: `skillsync init <url> --profile work`.

From then on the routine is: `skillsync sync` to pull what you changed
elsewhere, `skillsync push` after editing skills here. If the machine
already has skills as real directories in `~/.claude/skills/`, move each
one into the shared repo with `skillsync adopt ~/.claude/skills/<name>
--register` and push.

## Commands

### `skillsync init <git-url> [--path <dir>] [--profile <name>]`

Clone your skills repo (default location `~/.claude-skills`), write the local config, and link all auto-link skills. If the remote is empty, it scaffolds `skills/` plus a starter `manifest.yaml` and pushes them, so the first machine bootstraps the repo. Fails with a clear message if the target directory exists and is not a clone of that URL.

### `skillsync sync`

Pull the repo (`--ff-only`) and reconcile symlinks: create missing links for the effective auto-link set (manifest + profile), and remove links whose target skill no longer exists. Prints a `linked / removed / unchanged / unmanaged` summary.

`sync` **refuses to run** if the repo has uncommitted changes under `skills/` or `manifest.yaml` — it lists exactly what is dirty and tells you to `skillsync push` (or discard) first. It never stashes, and it never removes a working link, even for opt-in skills you linked by hand.

### `skillsync push [-m <message>]`

Stage everything under `skills/` and `manifest.yaml`, commit (default message `skillsync: update <changed skill names>`), fast-forward from the remote if it moved, and push. If local and remote histories have diverged it aborts cleanly: nothing is pushed, your commit stays safe locally, and it tells you how to resolve (e.g. `git -C ~/.claude-skills pull --rebase`).

### `skillsync add <name> [--no-auto-link]`

Scaffold `skills/<name>/SKILL.md` with a frontmatter template, register the skill in the manifest (`auto_link: true` unless `--no-auto-link`), and link it. Names must be lowercase alphanumeric with hyphens. Reminds you to `skillsync push`.

### `skillsync import <git-url> [--name <n>] [--path <subdir>] [--no-auto-link]`

Vendor a skill from any git repository: shallow-clone the URL, copy the skill content into your repo's `skills/` (the upstream `.git` is not copied — your repo stays the single source of truth), register it in the manifest with the source URL recorded, and link it. Works when `SKILL.md` sits at the repo root; for collection repos, point at one skill with `--path skills/foo` (the error message lists the candidates it found). The name comes from `--name`, else the SKILL.md frontmatter, else the repo name.

You can also paste a GitHub/GitLab **web URL** straight from the browser — blob or tree links, however deeply nested:

```sh
skillsync import https://github.com/mattpocock/skills/blob/main/skills/productivity/grill-me/SKILL.md
```

skillsync splits it into the clone URL, the branch, and the `--path` automatically (and records the branch as `source_ref` so `update` fetches the same one).

```yaml
# what import writes into manifest.yaml
cool-skill:
  auto_link: true
  source: https://github.com/someone/cool-skill
```

### `skillsync update <skill>`

Re-fetch an imported skill from its recorded `source` URL and replace the vendored copy, showing what changed. Refuses if the skill has uncommitted local edits (push or discard them first) and for skills without a `source`. Like all edits, the refresh is local until you `skillsync push`.

### `skillsync adopt <path> [--register]`

Move an existing real skill directory (e.g. `~/.claude/skills/foo`) into the repo's `skills/` and leave a symlink behind at the original location, so nothing breaks. With `--register` it is also added to the manifest with `auto_link: true`. Refuses if the repo already has a skill with that name.

### `skillsync link <skill>` / `skillsync unlink <skill>`

Link an opt-in skill into `~/.claude/skills/`, or remove a managed link (the skill stays in the repo). Both refuse to touch anything they don't manage: a real directory or a symlink pointing outside the repo is never clobbered or removed.

### `skillsync link <skill> --project [path]` / `skillsync unlink <skill> --project [path]`

Link a shared skill into a **project's** `.claude/skills/` instead of the global directory. The path defaults to the current directory and is walked up to the nearest `.git`, so it works from anywhere inside the project. Because the symlink contains a machine-specific absolute path, it must never be committed: `link --project` also appends `.claude/skills/<skill>` to the project's `.gitignore` (idempotently — no duplicates, existing lines untouched, file created if missing). `unlink --project` removes the link and the `.gitignore` line again. The same refuse-to-clobber rules apply as for global links.

```sh
cd ~/code/my-laravel-app
skillsync link laravel-conventions --project
```

### `skillsync status`

Repo path, active profile, git state (dirty files, ahead/behind), a per-skill link table (auto/opt-in, linked/broken), and any unmanaged entries.

### `skillsync list`

Every skill in the repo with its auto-link flag, link state, and the first line of its SKILL.md description.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | something you can fix (dirty tree, diverged history, name collision) — the message says how |
| 2 | unexpected error (bug, I/O failure) |

## Typical day

```sh
# machine A
skillsync add zsh-tricks        # scaffold + link
$EDITOR ~/.claude/skills/zsh-tricks/SKILL.md
skillsync push

# machine B
skillsync sync                  # zsh-tricks appears, linked
```

## Development

```sh
cargo test                              # unit + integration tests
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The integration tests in `tests/` drive the real binary against throwaway git remotes inside temp directories — no network and no access to your real `~/.claude`. See `ARCHITECTURE.md` for a plain-language tour of the code.
