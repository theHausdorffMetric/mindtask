//! `mindtask skill` — the agent skill that documents this binary, compiled in,
//! so the binary can print it, install it, and tell when an installed copy has
//! gone stale.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::CheckFailed;

/// `claude_skill/SKILL.md` as of this build.
pub const SKILL: &str = include_str!("../../claude_skill/SKILL.md");

/// The skills directory used when `--dir` is not given: `~/.claude/skills`.
fn default_dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .context("HOME is not set; pass --dir <SKILLS_DIR>")?;
    Ok(PathBuf::from(home).join(".claude").join("skills"))
}

/// The installed skill file: `<skills dir>/mindtask/SKILL.md`.
fn skill_file(dir: Option<PathBuf>) -> Result<PathBuf> {
    Ok(dir
        .map_or_else(default_dir, Ok)?
        .join("mindtask")
        .join("SKILL.md"))
}

/// The `documents-version` a skill file declares, if any.
fn documents_version(skill: &str) -> Option<&str> {
    skill.lines().find_map(|l| {
        l.trim()
            .strip_prefix("documents-version:")
            .map(|v| v.trim().trim_matches('"'))
    })
}

/// Print the bundled skill.
pub fn print() {
    say_raw!("{SKILL}");
}

/// Write the bundled skill into `<dir>/mindtask/SKILL.md`, atomically.
pub fn install(dir: Option<PathBuf>) -> Result<()> {
    let path = skill_file(dir)?;
    let before = std::fs::read_to_string(&path).ok();
    if before.as_deref() == Some(SKILL) {
        say!("{} is up to date.", path.display());
        return Ok(());
    }
    let parent = path.parent().expect("skill file has a parent");
    std::fs::create_dir_all(parent)
        .with_context(|| format!("cannot create {}", parent.display()))?;
    write_atomically(&path, SKILL).with_context(|| format!("cannot write {}", path.display()))?;
    match before.as_deref().map(documents_version) {
        None => say!("Installed the mindtask skill at {}", path.display()),
        Some(old) => say!(
            "Updated {} (documents {} → {})",
            path.display(),
            old.unwrap_or("an unknown version"),
            documents_version(SKILL).unwrap_or("?")
        ),
    }
    Ok(())
}

/// Compare the installed skill with the bundled one; a missing or different
/// copy fails the check (exit 3).
pub fn check(dir: Option<PathBuf>) -> Result<()> {
    let path = skill_file(dir)?;
    let bundled = documents_version(SKILL).unwrap_or("?");
    let installed = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            anyhow::bail!(CheckFailed(format!(
                "no mindtask skill at {}; install it with `mindtask skill install`",
                path.display()
            )));
        }
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    if installed == SKILL {
        say!("{} matches this mindtask ({bundled}).", path.display());
        return Ok(());
    }
    anyhow::bail!(CheckFailed(format!(
        "{} is stale: it documents {}, this binary is {bundled}; \
         update it with `mindtask skill install`",
        path.display(),
        documents_version(&installed).unwrap_or("an unknown version"),
    )));
}

/// Write through a sibling temp file and a rename, so a reader never sees a
/// half-written skill.
fn write_atomically(path: &Path, contents: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(contents.as_bytes())?;
    tmp.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o644))?;
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_skill_declares_the_crate_version() {
        assert_eq!(documents_version(SKILL), Some(env!("CARGO_PKG_VERSION")));
    }
}
