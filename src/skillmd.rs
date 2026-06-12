//! Reading fields out of a skill's `SKILL.md` YAML frontmatter.
//!
//! Deliberately not a full YAML parser: we only need simple one-line
//! `key: value` fields from the block between the `---` markers.

use std::path::Path;

/// The value of a top-level `key:` line in the frontmatter of
/// `<skill_dir>/SKILL.md`, with surrounding quotes stripped. Returns None
/// when the file, the frontmatter, or the key is missing.
pub fn frontmatter_field(skill_dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(skill_dir.join("SKILL.md")).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let prefix = format!("{key}:");
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix(&prefix) {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// First line of the `description:` field, used by `list`.
pub fn skill_description(skill_dir: &Path) -> Option<String> {
    frontmatter_field(skill_dir, "description")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skill(dir: &Path, skill_md: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), skill_md).unwrap();
    }

    #[test]
    fn fields_are_read_from_frontmatter() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(
            &dir,
            "---\nname: pdf-tricks\ndescription: Does the thing\n---\n\n# s\n",
        );
        assert_eq!(frontmatter_field(&dir, "name").unwrap(), "pdf-tricks");
        assert_eq!(skill_description(&dir).unwrap(), "Does the thing");
    }

    #[test]
    fn quoted_values_are_unquoted() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(&dir, "---\nname: \"quoted-name\"\n---\n");
        assert_eq!(frontmatter_field(&dir, "name").unwrap(), "quoted-name");
    }

    #[test]
    fn keys_outside_the_frontmatter_are_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(&dir, "---\ndescription: real\n---\n\nname: not-a-field\n");
        assert_eq!(frontmatter_field(&dir, "name"), None);
    }

    #[test]
    fn missing_frontmatter_yields_no_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        write_skill(&dir, "# just markdown\n");
        assert_eq!(skill_description(&dir), None);
    }

    #[test]
    fn missing_skill_md_yields_no_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("s");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(skill_description(&dir), None);
    }
}
