//! STRETCH GOAL (not implemented in v1): project-level skill links.
//!
//! Planned command: `skillsync link <skill> --project [path]`
//!
//! Design notes (see also README.md, "Project links" section):
//!
//! 1. Resolve the project root: the `[path]` argument, defaulting to the
//!    current directory. Walk up to the nearest directory containing
//!    `.git/` so the link lands in the project root, not a subdirectory.
//! 2. Create `<project>/.claude/skills/` if needed and symlink
//!    `<project>/.claude/skills/<skill>` -> `<repo>/skills/<skill>`,
//!    reusing [`crate::linker::create_link`] and the same refuse-to-clobber
//!    rules as the global `link` command.
//! 3. Append `.claude/skills/<skill>` to the project's `.gitignore`,
//!    idempotently: read the file first and only append if no existing
//!    line matches; create the file when missing.
//! 4. `skillsync unlink <skill> --project [path]` mirrors this: remove the
//!    managed symlink and (optionally) the `.gitignore` line.
//!
//! Project links are machine-local by design (symlink targets contain
//! machine-specific absolute paths), which is exactly why the link itself
//! must be gitignored while the skill content stays in the shared repo.

// TODO(v2): implement `run(skill: &str, project: Option<&Path>)` per the
// design above and wire a `--project` flag onto `link`/`unlink` in main.rs.
