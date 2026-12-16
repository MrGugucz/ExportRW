//! Pravidla pro rozpoznání DLC a seznam složek, které uživatel potvrdil jako freeware.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// Poskytovatelé, kteří se považují za DLC / oficiální obsah VŽDY
/// (nelze vypnout editací souboru).
pub const BUILTIN: &[&str] = &["Kuju", "RSC", "DTG", "RSDL"];

pub const DLC_FILE: &str = "dlc_seznam.txt";
pub const WHITELIST_FILE: &str = "potvrzeny_freeware.txt";

const DEFAULT_DLC_FILE: &str = "\
# Seznam DLC / placeného obsahu, který se NIKDY nekopíruje.
# Jeden záznam na řádek:
#   Poskytovatel            -> blokuje celou složku Assets\\Poskytovatel
#   Poskytovatel\\Produkt    -> blokuje jen Assets\\Poskytovatel\\Produkt
# Řádky začínající # jsou komentáře. Velikost písmen nehraje roli.
# Vždy (i bez tohoto souboru) jsou blokováni: Kuju, RSC, DTG, RSDL.
#
# Oficiální obsah Dovetail Games / Railsimulator.com
Kuju
RSC
DTG
RSDL
# Placené doplňky třetích stran (Steam DLC / payware)
AP
JustTrains
Aerosoft
RSSLO
VulcanProductions
ChrisTrains
3DTrains
VictoryWorks
Smokebox
MeshTools
DPSimulation
RivetGames
SkyhookGames
FastlineSimulation
# Sem si můžete doplnit další placený obsah, který máte nainstalovaný.
";

pub fn config_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Clone, Debug)]
pub struct Rules {
    /// (malými písmeny, původní zápis)
    entries: Vec<(String, String)>,
}

impl Rules {
    pub fn load() -> Rules {
        let path = config_dir().join(DLC_FILE);
        if !path.exists() {
            let _ = fs::write(&path, DEFAULT_DLC_FILE.replace('\n', "\r\n"));
        }
        let text = fs::read(&path)
            .map(|b| crate::xml::decode_text(&b))
            .unwrap_or_else(|_| DEFAULT_DLC_FILE.to_string());
        let mut entries: Vec<(String, String)> =
            BUILTIN.iter().map(|s| (s.to_lowercase(), s.to_string())).collect();
        for line in text.lines() {
            let l = line.trim().trim_matches(|c| c == '\\' || c == '/');
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let norm = l.replace('/', "\\");
            let lc = norm.to_lowercase();
            if !entries.iter().any(|(e, _)| *e == lc) {
                entries.push((lc, norm));
            }
        }
        Rules { entries }
    }

    /// Vrátí pravidlo, podle kterého je složka DLC (nebo None).
    pub fn matches(&self, provider: &str, product: &str) -> Option<String> {
        let p = provider.trim().to_lowercase();
        let full = format!("{}\\{}", p, product.trim().to_lowercase());
        self.entries
            .iter()
            .find(|(lc, _)| if lc.contains('\\') { *lc == full } else { *lc == p })
            .map(|(_, orig)| orig.clone())
    }
}

pub const EXCLUDED_FILE: &str = "vynechane_slozky.txt";

/// Zapamatovaný seznam složek (Poskytovatel\Produkt) v textovém souboru vedle programu.
/// Používá se pro potvrzený freeware i pro složky, které uživatel nechce kopírovat.
#[derive(Clone, Debug, Default)]
pub struct Whitelist {
    set: BTreeSet<String>,
    file: &'static str,
    header: &'static str,
}

impl Whitelist {
    /// Složky s archivy .ap, u kterých uživatel výslovně potvrdil, že NEJDE o DLC.
    pub fn load() -> Whitelist {
        Self::load_file(
            WHITELIST_FILE,
            "# Složky s archivy .ap, u kterých uživatel potvrdil, že NEJSOU DLC (freeware).\r\n",
        )
    }

    /// Složky, které uživatel nechce kopírovat (např. neveřejné objekty).
    pub fn load_excluded() -> Whitelist {
        Self::load_file(
            EXCLUDED_FILE,
            "# Složky, které se NEKOPÍRUJÍ (vynechané uživatelem, např. neveřejné objekty).\r\n\
             # Jedna složka na řádek ve tvaru Poskytovatel\\Produkt.\r\n",
        )
    }

    fn load_file(file: &'static str, header: &'static str) -> Whitelist {
        let path = config_dir().join(file);
        let mut set = BTreeSet::new();
        if let Ok(b) = fs::read(&path) {
            for line in crate::xml::decode_text(&b).lines() {
                let l = line.trim();
                if !l.is_empty() && !l.starts_with('#') {
                    set.insert(l.replace('/', "\\").to_lowercase());
                }
            }
        }
        Whitelist { set, file, header }
    }

    pub fn contains(&self, provider: &str, product: &str) -> bool {
        self.set.contains(&format!("{provider}\\{product}").to_lowercase())
    }

    pub fn set(&mut self, provider: &str, product: &str, on: bool) {
        let k = format!("{provider}\\{product}").to_lowercase();
        if on {
            self.set.insert(k);
        } else {
            self.set.remove(&k);
        }
        if self.file.is_empty() {
            return;
        }
        let mut out = String::from(self.header);
        for s in &self.set {
            out.push_str(s);
            out.push_str("\r\n");
        }
        let _ = fs::write(config_dir().join(self.file), out);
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
