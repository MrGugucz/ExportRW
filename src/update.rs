//! Automatická aktualizace z GitHub Releases.
//!
//! Aplikace se podívá na poslední vydání, a pokud je novější, stáhne instalátor
//! `ts-objekty-setup.exe` a jeho podpis `ts-objekty-setup.exe.sig`.
//! Instalátor se spustí JEN tehdy, když podpis (Ed25519) sedí s veřejným klíčem
//! zabudovaným v aplikaci. Bez soukromého klíče tedy nikdo nemůže podvrhnout aktualizaci.

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

/// GitHub repozitář „vlastník/název“, ze kterého se stahují aktualizace.
pub const REPO: &str = "MrGugucz/ExportRW";
pub const SETUP_ASSET: &str = "ts-objekty-setup.exe";
const PUBLIC_KEY_HEX: &str = include_str!("../update_public_key.txt");

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub setup_url: String,
    pub sig_url: String,
}

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn enabled() -> bool {
    !REPO.starts_with("OWNER/")
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    parse_ver(remote) > parse_ver(local)
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.len() % 2 != 0 {
        return Err("neplatný hex".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "neplatný hex".to_string()))
        .collect()
}

pub fn verify(data: &[u8], sig_hex: &str) -> Result<(), String> {
    let pk: [u8; 32] = hex_decode(PUBLIC_KEY_HEX)?
        .try_into()
        .map_err(|_| "veřejný klíč má špatnou délku".to_string())?;
    let vk = VerifyingKey::from_bytes(&pk).map_err(|e| e.to_string())?;
    let sig: [u8; 64] = hex_decode(sig_hex)?
        .try_into()
        .map_err(|_| "podpis má špatnou délku".to_string())?;
    vk.verify(data, &Signature::from_bytes(&sig))
        .map_err(|_| tr!("podpis nesouhlasí", "the signature doesn't match").to_string())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("ts-objekty-export/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Zjistí, zda je na GitHubu novější verze.
pub fn check() -> Result<Option<UpdateInfo>, String> {
    if !enabled() {
        return Ok(None);
    }
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = agent()
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("vydání nemá tag")?;
    if !is_newer(tag, current()) {
        return Ok(None);
    }
    let assets = v["assets"].as_array().ok_or("vydání nemá soubory")?;
    let url_of = |name: &str| {
        assets
            .iter()
            .find(|a| a["name"].as_str() == Some(name))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_string)
    };
    match (url_of(SETUP_ASSET), url_of(&format!("{SETUP_ASSET}.sig"))) {
        (Some(setup_url), Some(sig_url)) => Ok(Some(UpdateInfo {
            version: tag.trim_start_matches(['v', 'V']).to_string(),
            setup_url,
            sig_url,
        })),
        _ => Ok(None),
    }
}

/// Stáhne instalátor, ověří podpis a spustí ho. Volající pak musí aplikaci ukončit.
pub fn download_and_run(info: &UpdateInfo, progress: &dyn Fn(&str, f32)) -> Result<(), String> {
    progress(tr!("Stahuji podpis…", "Downloading the signature…"), 0.0);
    let sig = agent()
        .get(&info.sig_url)
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;

    let resp = agent().get(&info.setup_url).call().map_err(|e| e.to_string())?;
    let total: u64 = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut data = Vec::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if total > 0 {
            progress(
                &trf!("Stahuji verzi {}: {} / {} kB", "Downloading version {}: {} / {} kB", info.version, data.len() / 1024, total / 1024),
                data.len() as f32 / total as f32,
            );
        }
    }

    progress(tr!("Ověřuji podpis…", "Verifying the signature…"), 1.0);
    verify(&data, &sig).map_err(|e| trf!("Aktualizace ZABLOKOVÁNA – {e}.", "Update BLOCKED – {e}."))?;

    let dir = std::env::temp_dir().join("ts-objekty-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let setup: PathBuf = dir.join(SETUP_ASSET);
    std::fs::write(&setup, &data).map_err(|e| e.to_string())?;

    let app_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .ok_or("nelze zjistit složku aplikace")?;
    std::process::Command::new(&setup)
        .arg("--update")
        .arg("--dir")
        .arg(&app_dir)
        .current_dir(&dir)
        .spawn()
        .map_err(|e| trf!("Nelze spustit instalátor: {e}", "Can't start the installer: {e}"))?;
    Ok(())
}
