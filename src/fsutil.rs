//! Small filesystem helpers shared by commands.

use std::path::Path;

use anyhow::{Context, Result};

/// Recursively copy `source` into `dest` (creating it), skipping entries
/// whose name is in `top_level_exclude` - only at the top level. Used by
/// `adopt` (no exclusions) and `import` (excludes `.git`).
pub fn copy_dir_recursive(source: &Path, dest: &Path, top_level_exclude: &[&str]) -> Result<()> {
    std::fs::create_dir_all(dest)
        .with_context(|| format!("could not create {}", dest.display()))?;
    for entry in
        std::fs::read_dir(source).with_context(|| format!("could not read {}", source.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        if top_level_exclude
            .iter()
            .any(|excluded| name.to_str() == Some(excluded))
        {
            continue;
        }
        let target = dest.join(&name);
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target, &[])?;
        } else {
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("could not copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_nested_directories_and_files() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("top.txt"), "top").unwrap();
        std::fs::write(src.join("sub/nested.txt"), "nested").unwrap();

        let dest = tmp.path().join("dest");
        copy_dir_recursive(&src, &dest, &[]).unwrap();

        assert_eq!(
            std::fs::read_to_string(dest.join("top.txt")).unwrap(),
            "top"
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("sub/nested.txt")).unwrap(),
            "nested"
        );
    }

    #[test]
    fn excludes_only_apply_at_the_top_level() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        // a top-level .git (skipped) and a nested dir also called .git (kept)
        std::fs::create_dir_all(src.join(".git")).unwrap();
        std::fs::write(src.join(".git/config"), "git internals").unwrap();
        std::fs::create_dir_all(src.join("docs/.git")).unwrap();
        std::fs::write(src.join("docs/.git/note.txt"), "not really git").unwrap();
        std::fs::write(src.join("SKILL.md"), "skill").unwrap();

        let dest = tmp.path().join("dest");
        copy_dir_recursive(&src, &dest, &[".git"]).unwrap();

        assert!(
            !dest.join(".git").exists(),
            "top-level .git must be skipped"
        );
        assert!(dest.join("SKILL.md").is_file());
        assert!(dest.join("docs/.git/note.txt").is_file());
    }
}
