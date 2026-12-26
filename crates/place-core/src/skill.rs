//! What an agent needs to use the library: the command, and the instructions that teach it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const SKILL: &str = include_str!("../../../skill/SKILL.md");

/// Writes the skill for every agent found on this computer and returns the files.
pub fn install() -> Result<Vec<PathBuf>> {
    let home = dirs::home_dir().context("no home folder")?;
    let mut out = Vec::new();
    for agent in [".agents", ".claude", ".codex"] {
        if !home.join(agent).is_dir() {
            continue;
        }
        let dir = home.join(agent).join("skills/ui-place");
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("SKILL.md");
        std::fs::write(&file, SKILL)?;
        out.push(file);
    }
    if out.is_empty() {
        bail!("found no agent folder (~/.claude, ~/.codex or ~/.agents)");
    }
    Ok(out)
}

/// Puts the command that comes inside the app in `~/.local/bin`. It is a link, so it is updated
/// with the app.
pub fn link_command(command: &Path) -> Result<PathBuf> {
    link_in(&dirs::home_dir().context("no home folder")?, command)
}

fn link_in(home: &Path, command: &Path) -> Result<PathBuf> {
    // Both places are gone later: a disk image, and where macOS runs an app that was not moved.
    if command.starts_with("/Volumes") || command.iter().any(|p| p == "AppTranslocation") {
        bail!("move the app to your Applications folder first, and open it from there");
    }
    let name = command.file_name().context("not a file")?;
    let bin = home.join(".local/bin");
    std::fs::create_dir_all(&bin)?;
    let link = bin.join(name);
    let new = bin.join(format!(".{}-new", name.to_string_lossy()));
    let _ = std::fs::remove_file(&new);
    std::os::unix::fs::symlink(command, &new)?;
    std::fs::rename(&new, &link)
        .with_context(|| format!("could not replace {}", link.display()))?;
    Ok(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_linked_and_replaces_an_older_one() {
        let home = tempfile::tempdir().unwrap();
        let command = home.path().join("App.app/uiplace");
        std::fs::create_dir_all(command.parent().unwrap()).unwrap();
        std::fs::write(&command, "new").unwrap();
        for _ in 0..2 {
            let link = link_in(home.path(), &command).unwrap();
            assert_eq!(std::fs::read(&link).unwrap(), b"new");
            std::fs::remove_file(&link).unwrap();
            std::fs::write(&link, "old").unwrap();
        }
        for gone in [
            "/Volumes/UI Place/UI Place.app/Contents/MacOS/uiplace",
            "/private/var/folders/x/T/AppTranslocation/1/d/UI Place.app/Contents/MacOS/uiplace",
        ] {
            assert!(link_in(home.path(), Path::new(gone)).is_err());
        }
    }
}
