use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{env, fs, process::Command};

const INSTALLER: &str = include_str!("../scripts/setup-iterm2.py");
const PROFILE: &str = "Library/Application Support/iTerm2/DynamicProfiles/Koala.json";

fn revision() -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, INSTALLER.as_bytes());
    STANDARD.encode(digest)
}

pub fn install(refresh: bool) -> Result<()> {
    let mut command = Command::new("python3");
    command.args(["-I", "-c", INSTALLER, &revision()]);
    if refresh {
        command.arg("--refresh");
    }
    let status = command
        .status()
        .context("Running iTerm2 setup requires Python 3 on PATH")?;
    anyhow::ensure!(status.success(), "iTerm2 profile setup failed");
    Ok(())
}

fn needs_refresh(document: &[u8]) -> bool {
    let Ok(profile) = serde_json::from_slice::<serde_json::Value>(document) else {
        return false;
    };
    profile["Koala Shortcut Revision"]
        .as_str()
        .is_some_and(|installed| installed != revision())
}

pub fn refresh_if_installed() {
    if env::var("TERM_PROGRAM").as_deref() != Ok("iTerm.app") {
        return;
    }
    let Some(path) = dirs::home_dir().map(|home| home.join(PROFILE)) else {
        return;
    };
    if let Ok(document) = fs::read(path)
        && needs_refresh(&document)
        && let Err(error) = install(true)
    {
        eprintln!("Could not refresh iTerm2 shortcuts: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_only_when_an_opted_in_profile_is_outdated() {
        let current = serde_json::json!({"Koala Shortcut Revision": revision()});
        assert!(!needs_refresh(&serde_json::to_vec(&current).unwrap()));
        assert!(!needs_refresh(br#"{"Profiles": []}"#));
        assert!(needs_refresh(br#"{"Koala Shortcut Revision": "older"}"#));
    }
}
