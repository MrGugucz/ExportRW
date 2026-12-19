//! DLC (placený obsah), vynechané složky a tvůrci, potvrzený freeware.
//!
//! Placení tvůrci jsou zabudovaní přímo v programu a nejdou vypnout. Vlastní nastavení
//! uživatele je v souboru `nastaveni.dat` vedle programu: zašifrované a podepsané, takže
//! se mění jen v aplikaci. Ruční úprava souboru se pozná a takové nastavení se nepoužije
//! (zabudované DLC platí vždy). Program je open source, takže tohle nechrání před
//! cíleným obejitím – jen před běžnou úpravou v Poznámkovém bloku.

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Placený a oficiální obsah, který se NIKDY nekopíruje (nejde vypnout).
pub const BUILTIN: &[&str] = &[
    // Dovetail Games / Railsimulator.com
    "Kuju",
    "RSC",
    "DTG",
    "RSDL",
    // placené doplňky třetích stran (Steam DLC / payware)
    "AP",
    "JustTrains",
    "Aerosoft",
    "RSSLO",
    "VulcanProductions",
    "ChrisTrains",
    "3DTrains",
    "VictoryWorks",
    "Smokebox",
    "MeshTools",
    "DPSimulation",
    "RivetGames",
    "SkyhookGames",
    "FastlineSimulation",
];

pub const SETTINGS_FILE: &str = "nastaveni.dat";
/// Textové soubory starších verzí (do 1.3.3): při prvním spuštění se převezmou a smažou.
pub const OLD_FILES: [&str; 3] = ["dlc_seznam.txt", "vynechane_slozky.txt", "potvrzeny_freeware.txt"];

pub fn config_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn lc(s: &str) -> String {
    s.trim().trim_matches(|c| c == '\\' || c == '/').replace('/', "\\").to_lowercase()
}

fn folder(provider: &str, product: &str) -> String {
    format!("{}\\{}", lc(provider), lc(product))
}

// ---------------------------------------------------------------------------
// Šifrování souboru s nastavením
// ---------------------------------------------------------------------------

const MAGIC: &[u8] = b"ExportRW-nastaveni-1\n";
const KEY: &[u8] = b"ExportRW: nastaveni se meni jen v aplikaci";

fn xor_stream(nonce: &[u8], data: &mut [u8]) {
    for (i, chunk) in data.chunks_mut(32).enumerate() {
        let block = Sha256::new().chain_update(KEY).chain_update(nonce).chain_update((i as u64).to_le_bytes()).finalize();
        for (b, k) in chunk.iter_mut().zip(block.iter()) {
            *b ^= k;
        }
    }
}

fn tag(nonce: &[u8], ct: &[u8]) -> [u8; 32] {
    Sha256::new().chain_update(KEY).chain_update(b"podpis").chain_update(nonce).chain_update(ct).finalize().into()
}

fn seal(plain: &str) -> Vec<u8> {
    let mut nonce = [0u8; 16];
    let _ = getrandom::getrandom(&mut nonce);
    let mut ct = plain.as_bytes().to_vec();
    xor_stream(&nonce, &mut ct);
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&tag(&nonce, &ct));
    out.extend_from_slice(&ct);
    out
}

/// None = soubor není náš nebo byl změněn mimo aplikaci.
fn open(data: &[u8]) -> Option<String> {
    let rest = data.strip_prefix(MAGIC)?;
    if rest.len() < 48 {
        return None;
    }
    let (nonce, rest) = rest.split_at(16);
    let (t, ct) = rest.split_at(32);
    if tag(nonce, ct) != t {
        return None;
    }
    let mut plain = ct.to_vec();
    xor_stream(nonce, &mut plain);
    String::from_utf8(plain).ok()
}

// ---------------------------------------------------------------------------
// Nastavení
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// Placený obsah doplněný uživatelem: „Tvůrce“ nebo „Tvůrce\Složka“ (zápis jako zadal).
    pub dlc: Vec<String>,
    /// Vynechaní celí tvůrci (malými písmeny).
    pub excluded_creators: BTreeSet<String>,
    /// Vynechané jednotlivé složky „tvůrce\složka“ (malými písmeny).
    pub excluded_folders: BTreeSet<String>,
    /// Výjimky: složky vynechaného tvůrce, které se přesto kopírují (malými písmeny).
    pub allowed: BTreeSet<String>,
    /// Složky s archivy .ap potvrzené jako freeware (malými písmeny).
    pub freeware: BTreeSet<String>,
    /// Soubor s nastavením byl změněn mimo aplikaci, proto se nepoužil.
    pub tampered: bool,
    /// Kam se ukládá (None = neukládá se, např. v testech).
    path: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Settings {
        Self::load_from(&config_dir())
    }

    pub fn load_from(dir: &Path) -> Settings {
        let path = dir.join(SETTINGS_FILE);
        let mut s = Settings { path: Some(path.clone()), ..Default::default() };
        match fs::read(&path) {
            Ok(b) => match open(&b) {
                Some(t) => s.parse(&t),
                None => s.tampered = true,
            },
            Err(_) => {
                // první spuštění této verze: převezmeme staré textové soubory
                s.migrate(dir);
                if s.save().is_ok() {
                    for f in OLD_FILES {
                        let _ = fs::remove_file(dir.join(f));
                    }
                }
            }
        }
        s
    }

    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            let Some((kind, v)) = line.split_once(' ') else { continue };
            match kind {
                "D" => self.push_dlc(v),
                "X" => {
                    self.excluded_creators.insert(lc(v));
                }
                "F" => {
                    self.excluded_folders.insert(lc(v));
                }
                "A" => {
                    self.allowed.insert(lc(v));
                }
                "W" => {
                    self.freeware.insert(lc(v));
                }
                _ => {}
            }
        }
    }

    fn to_text(&self) -> String {
        let mut t = String::new();
        let mut add = |k: &str, v: &str| {
            t.push_str(k);
            t.push(' ');
            t.push_str(v);
            t.push('\n');
        };
        self.dlc.iter().for_each(|v| add("D", v));
        self.excluded_creators.iter().for_each(|v| add("X", v));
        self.excluded_folders.iter().for_each(|v| add("F", v));
        self.allowed.iter().for_each(|v| add("A", v));
        self.freeware.iter().for_each(|v| add("W", v));
        t
    }

    fn migrate(&mut self, dir: &Path) {
        let read = |f: &str| -> Vec<String> {
            fs::read(dir.join(f))
                .map(|b| {
                    crate::xml::decode_text(&b)
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty() && !l.starts_with('#'))
                        .collect()
                })
                .unwrap_or_default()
        };
        for l in read(OLD_FILES[0]) {
            if !is_builtin(&l) {
                self.push_dlc(&l);
            }
        }
        for l in read(OLD_FILES[1]) {
            let v = lc(&l);
            if v.contains('\\') {
                self.excluded_folders.insert(v);
            } else if !v.is_empty() {
                self.excluded_creators.insert(v);
            }
        }
        for l in read(OLD_FILES[2]) {
            self.freeware.insert(lc(&l));
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(p) = &self.path else { return Ok(()) };
        fs::write(p, seal(&self.to_text())).map_err(|e| trf!("Nastavení nejde uložit: {e}", "Settings can't be saved: {e}"))
    }

    fn save_quiet(&mut self) {
        // po uložení už platí to, co je v aplikaci – upozornění na ruční úpravu zmizí
        if self.save().is_ok() {
            self.tampered = false;
        }
    }

    // --- DLC ---

    fn push_dlc(&mut self, v: &str) {
        let v = v.trim().trim_matches(|c| c == '\\' || c == '/').replace('/', "\\");
        if !v.is_empty() && !self.dlc.iter().any(|x| lc(x) == lc(&v)) {
            self.dlc.push(v);
        }
    }

    /// Přidá placený obsah: „Tvůrce“ nebo „Tvůrce\Složka“.
    pub fn add_dlc(&mut self, entry: &str) -> Result<(), String> {
        let v = entry.trim().trim_matches(|c| c == '\\' || c == '/').replace('/', "\\");
        if v.is_empty() {
            return Err(tr!("Zadejte tvůrce (např. JustTrains) nebo složku (Tvůrce\\Složka).", "Enter a creator (e.g. JustTrains) or a folder (Creator\\Folder).").into());
        }
        if v.contains("..") || v.contains([':', '*', '?', '"', '<', '>', '|']) || v.matches('\\').count() > 1 {
            return Err(tr!("Zadejte jen „Tvůrce“ nebo „Tvůrce\\Složka“ – tak, jak jsou ve složce Assets.", "Enter just “Creator” or “Creator\\Folder” – as they are in the Assets folder.").into());
        }
        if is_builtin(&v) || self.dlc.iter().any(|x| lc(x) == lc(&v)) {
            return Err(trf!("„{v}“ už v seznamu DLC je.", "“{v}” is already in the DLC list."));
        }
        self.dlc.push(v);
        self.save_quiet();
        Ok(())
    }

    pub fn remove_dlc(&mut self, entry: &str) {
        self.dlc.retain(|x| lc(x) != lc(entry));
        self.save_quiet();
    }

    pub fn rules(&self) -> Rules {
        let mut entries: Vec<(String, String)> = BUILTIN.iter().map(|s| (s.to_lowercase(), s.to_string())).collect();
        for d in &self.dlc {
            entries.push((lc(d), d.clone()));
        }
        Rules { entries }
    }

    // --- vynechání ---

    pub fn creator_excluded(&self, provider: &str) -> bool {
        self.excluded_creators.contains(&lc(provider))
    }

    pub fn is_excluded(&self, provider: &str, product: &str) -> bool {
        let f = folder(provider, product);
        self.excluded_folders.contains(&f) || (self.creator_excluded(provider) && !self.allowed.contains(&f))
    }

    /// Zaškrtnutí/odškrtnutí jedné složky v tabulce. U vynechaného tvůrce se tím
    /// přidává/odebírá výjimka (může jich být víc).
    pub fn set_folder_copy(&mut self, provider: &str, product: &str, copy: bool) {
        let f = folder(provider, product);
        if self.creator_excluded(provider) {
            self.excluded_folders.remove(&f);
            if copy {
                self.allowed.insert(f);
            } else {
                self.allowed.remove(&f);
            }
        } else if copy {
            self.excluded_folders.remove(&f);
        } else {
            self.excluded_folders.insert(f);
        }
        self.save_quiet();
    }

    /// Vynechá celého tvůrce (copy = false), nebo ho zase povolí (copy = true).
    /// Vynechání zachová dřív nastavené výjimky; povolení zruší i vynechání jeho
    /// jednotlivých složek a výjimky (už nejsou potřeba).
    pub fn set_creator_copy(&mut self, provider: &str, copy: bool) {
        let p = lc(provider);
        let prefix = format!("{p}\\");
        if copy {
            self.excluded_creators.remove(&p);
            self.excluded_folders.retain(|f| !f.starts_with(&prefix));
            self.allowed.retain(|f| !f.starts_with(&prefix));
        } else {
            self.excluded_creators.insert(p);
            self.excluded_folders.retain(|f| !f.starts_with(&prefix));
        }
        self.save_quiet();
    }

    /// Vynechání zadané v okně nastavení: „Tvůrce“ (celý) nebo „Tvůrce\Složka“.
    pub fn add_exclusion(&mut self, entry: &str) -> Result<(), String> {
        let v = lc(entry);
        if v.is_empty() {
            return Err(tr!("Zadejte tvůrce nebo složku (Tvůrce\\Složka).", "Enter a creator or a folder (Creator\\Folder).").into());
        }
        if v.contains("..") || v.contains([':', '*', '?', '"', '<', '>', '|']) || v.matches('\\').count() > 1 {
            return Err(tr!("Zadejte jen „Tvůrce“ nebo „Tvůrce\\Složka“ – tak, jak jsou ve složce Assets.", "Enter just “Creator” or “Creator\\Folder” – as they are in the Assets folder.").into());
        }
        match v.split_once('\\') {
            Some((p, q)) => self.set_folder_copy(p, q, false),
            None => self.set_creator_copy(&v, false),
        }
        Ok(())
    }

    pub fn remove_freeware(&mut self, f: &str) {
        self.freeware.remove(&lc(f));
        self.save_quiet();
    }

    pub fn remove_exception(&mut self, f: &str) {
        self.allowed.remove(&lc(f));
        self.save_quiet();
    }

    pub fn include_folder(&mut self, f: &str) {
        self.excluded_folders.remove(&lc(f));
        self.save_quiet();
    }

    // --- freeware ---

    pub fn set_freeware(&mut self, provider: &str, product: &str, on: bool) {
        let f = folder(provider, product);
        if on {
            self.freeware.insert(f);
        } else {
            self.freeware.remove(&f);
        }
        self.save_quiet();
    }

    pub fn freeware_list(&self) -> Whitelist {
        Whitelist { set: self.freeware.clone() }
    }

    /// Zahodí nastavení změněné mimo aplikaci a uloží čisté.
    pub fn reset(&mut self) {
        let path = self.path.take();
        *self = Settings { path, ..Default::default() };
        self.save_quiet();
    }
}

pub fn is_builtin(entry: &str) -> bool {
    let e = lc(entry);
    BUILTIN.iter().any(|b| b.to_lowercase() == e)
}

#[derive(Clone, Debug)]
pub struct Rules {
    /// (malými písmeny, původní zápis)
    entries: Vec<(String, String)>,
}

impl Rules {
    pub fn load() -> Rules {
        Settings::load().rules()
    }

    /// Vrátí pravidlo, podle kterého je složka DLC (nebo None).
    pub fn matches(&self, provider: &str, product: &str) -> Option<String> {
        let p = lc(provider);
        let full = folder(provider, product);
        self.entries
            .iter()
            .find(|(l, _)| if l.contains('\\') { *l == full } else { *l == p })
            .map(|(_, orig)| orig.clone())
    }

    /// Týká se některé pravidlo tohoto tvůrce (celého nebo jen některé jeho složky)?
    pub fn touches_provider(&self, provider: &str) -> bool {
        let p = lc(provider);
        self.entries.iter().any(|(l, _)| l.split('\\').next() == Some(p.as_str()))
    }
}

/// Složky s archivy .ap, u kterých uživatel potvrdil, že NEJDE o DLC.
#[derive(Clone, Debug, Default)]
pub struct Whitelist {
    set: BTreeSet<String>,
}

impl Whitelist {
    pub fn load() -> Whitelist {
        Settings::load().freeware_list()
    }

    pub fn contains(&self, provider: &str, product: &str) -> bool {
        self.set.contains(&folder(provider, product))
    }
}

/// Oficiální tratě DTG mají GUID ve tvaru 000000xx-x000-0000-0000-0000000020yy.
pub fn is_official_route_guid(guid: &str) -> bool {
    let g = guid.to_lowercase();
    let parts: Vec<&str> = g.split('-').collect();
    parts.len() == 5
        && parts[0].starts_with("000000")
        && parts[2] == "0000"
        && parts[3] == "0000"
        && parts[4].len() == 12
        && parts[4].starts_with("0000000020")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("exportrw_test_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn builtin_dlc_cannot_be_removed() {
        let mut s = Settings::default();
        s.remove_dlc("AP");
        assert!(s.rules().matches("AP", "Cokoli").is_some());
        assert!(s.rules().matches("kuju", "RailSimulator").is_some());
        assert!(s.add_dlc("JustTrains").is_err(), "zabudované už v seznamu je");
        assert!(s.add_dlc("Autor\\Placene").is_ok());
        assert!(s.rules().matches("autor", "placene").is_some());
        assert!(s.rules().matches("Autor", "Zdarma").is_none());
        assert!(s.add_dlc("..\\x").is_err());
    }

    #[test]
    fn creator_with_several_exceptions() {
        let mut s = Settings::default();
        s.set_creator_copy("CS_addon", false);
        assert!(s.is_excluded("CS_addon", "Josef72"));
        // víc výjimek u jednoho tvůrce
        s.set_folder_copy("CS_addon", "Hekl", true);
        s.set_folder_copy("CS_addon", "KaMat", true);
        assert!(!s.is_excluded("CS_addon", "Hekl"));
        assert!(!s.is_excluded("cs_addon", "kamat"));
        assert!(s.is_excluded("CS_addon", "Josef72"));
        // odškrtnutí výjimky
        s.set_folder_copy("CS_addon", "Hekl", false);
        assert!(s.is_excluded("CS_addon", "Hekl"));
        // povolení tvůrce zruší vynechání i výjimky
        s.set_creator_copy("CS_addon", true);
        assert!(!s.is_excluded("CS_addon", "Josef72"));
        assert!(s.allowed.is_empty());
        // jednotlivá složka bez vynechaného tvůrce
        s.set_folder_copy("Juraj", "Tunely", false);
        assert!(s.is_excluded("Juraj", "Tunely"));
        assert!(!s.is_excluded("Juraj", "Stations"));
    }

    #[test]
    fn saved_encrypted_and_tamper_detected() {
        let d = tmp("seal");
        let mut s = Settings::load_from(&d);
        s.set_creator_copy("Josef72", false);
        s.add_dlc("Placeny").unwrap();
        let raw = fs::read(d.join(SETTINGS_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&raw).to_lowercase().contains("josef72"), "nesmí být čitelné");
        let s2 = Settings::load_from(&d);
        assert!(!s2.tampered);
        assert!(s2.creator_excluded("josef72"));
        assert!(s2.rules().matches("Placeny", "x").is_some());
        // ruční změna souboru
        let mut bad = raw.clone();
        let n = bad.len();
        bad[n - 1] ^= 1;
        fs::write(d.join(SETTINGS_FILE), bad).unwrap();
        let s3 = Settings::load_from(&d);
        assert!(s3.tampered);
        assert!(!s3.creator_excluded("josef72"));
        assert!(s3.rules().matches("AP", "x").is_some(), "zabudované DLC platí vždy");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn old_txt_files_are_migrated() {
        let d = tmp("migrate");
        fs::write(d.join("dlc_seznam.txt"), "# komentar\r\nKuju\r\nAP\r\nMujPlaceny\r\nAutor\\Produkt\r\n").unwrap();
        fs::write(d.join("vynechane_slozky.txt"), "# x\r\ncs_addon\\josef72\r\n").unwrap();
        fs::write(d.join("potvrzeny_freeware.txt"), "pikku\\vehicles\r\n").unwrap();
        let s = Settings::load_from(&d);
        assert_eq!(s.dlc, vec!["MujPlaceny".to_string(), "Autor\\Produkt".to_string()]);
        assert!(s.is_excluded("CS_addon", "Josef72"));
        assert!(s.freeware_list().contains("Pikku", "Vehicles"));
        for f in OLD_FILES {
            assert!(!d.join(f).exists(), "{f} se má po převzetí smazat");
        }
        assert!(Settings::load_from(&d).is_excluded("cs_addon", "josef72"));
        let _ = fs::remove_dir_all(&d);
    }
}
