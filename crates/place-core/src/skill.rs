//! The instructions that teach an agent to use the library.

use std::path::PathBuf;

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
