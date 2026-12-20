//! Načtení trati, sběr odkazů na objekty (blueprinty) a analýza složek v Assets.

use crate::dlc::{self, Rules, Whitelist};
use crate::serz::{self, Visitor};
use crate::xml;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub type Progress<'a> = &'a (dyn Fn(&str, f32) + Sync);
pub type Key = (String, String);

pub fn key(prov: &str, prod: &str) -> Key {
    (prov.trim().to_lowercase(), prod.trim().to_lowercase())
}

fn ext_lc(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub(crate) fn norm_path(s: &str) -> String {
    fix_mojibake(s).trim().replace('/', "\\").trim_start_matches('\\').to_lowercase()
}

/// Horní polovina Windows-1250 (bajty 0x80–0xFF).
const CP1250_HIGH: [char; 128] = [
    '€', '\u{81}', '‚', '\u{83}', '„', '…', '†', '‡', '\u{88}', '‰', 'Š', '‹', 'Ś', 'Ť', 'Ž', 'Ź', //
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '\u{98}', '™', 'š', '›', 'ś', 'ť', 'ž', 'ź', //
    '\u{a0}', 'ˇ', '˘', 'Ł', '¤', 'Ą', '¦', '§', '¨', '©', 'Ş', '«', '¬', '\u{ad}', '®', 'Ż', //
    '°', '±', '˛', 'ł', '´', 'µ', '¶', '·', '¸', 'ą', 'ş', '»', 'Ľ', '˝', 'ľ', 'ż', //
    'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç', 'Č', 'É', 'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď', //
    'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×', 'Ř', 'Ů', 'Ú', 'Ű', 'Ü', 'Ý', 'Ţ', 'ß', //
    'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç', 'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď', //
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷', 'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
];

/// Opraví poškozenou diakritiku v datech trati. Některé editory uložily znak
/// z Windows-1250 s kódem 0xXX jako U+FFXX (např. „ý“ 0xFD → U+FFFD „�“,
/// „á“ 0xE1 → U+FFE1 „￡“). Skutečné názvy složek takové znaky nemají,
/// takže bez opravy by se objekt nenašel, i když na disku je.
pub fn fix_mojibake(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.chars().any(|c| ('\u{FF80}'..='\u{FFFF}').contains(&c)) {
        return std::borrow::Cow::Borrowed(s);
    }
    s.chars()
        .map(|c| match c as u32 {
            v @ 0xFF80..=0xFFFF => CP1250_HIGH[(v - 0xFF80) as usize],
            _ => c,
        })
        .collect::<String>()
        .into()
}

/// Spojí a znormalizuje relativní cesty (řeší `.` a `..`), vše malými písmeny.
fn join_norm(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for c in base.split('\\').chain(rel.split('\\')) {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            c => parts.push(c),
        }
    }
    Some(parts.join("\\"))
}

fn split_ext(rel: &str) -> (&str, &str) {
    let last = rel.rfind('\\').map(|i| i + 1).unwrap_or(0);
    match rel[last..].rfind('.') {
        Some(d) if d > 0 => (&rel[..last + d], &rel[last + d + 1..]),
        _ => (rel, ""),
    }
}

fn parent_of(rel: &str) -> &str {
    rel.rfind('\\').map(|i| &rel[..i]).unwrap_or("")
}

const PATH_EXTS: &[&str] = &[
    "igs", "geopcdx", "ace", "dds", "tga", "png", "bmp", "tgpcdx", "wav", "dav", "lua", "out", "xml", "bin",
    "xsec", "proxybin", "proxyxml", "cost",
];

/// Vypadá textová hodnota jako odkaz na soubor?
fn looks_like_path(t: &str) -> bool {
    let t = t.trim();
    if t.len() < 3 || t.len() > 260 || t.contains([':', '<', '>', '"', '|', '*', '?', '\n']) {
        return false;
    }
    if t.contains('\\') || t.contains('/') || t.starts_with('[') {
        return true;
    }
    let (_, e) = split_ext(t);
    PATH_EXTS.contains(&e.to_lowercase().as_str())
}

/// Vyčistí odkaz: lomítka, malá písmena, odstraní prefix textury typu `[00]`.
fn clean_ref(t: &str) -> String {
    let s = norm_path(t);
    let last = s.rfind('\\').map(|i| i + 1).unwrap_or(0);
    let (head, tail) = s.split_at(last);
    let tail = match (tail.starts_with('['), tail.find(']')) {
        (true, Some(e)) if e <= 6 => &tail[e + 1..],
        _ => tail,
    };
    format!("{head}{tail}")
}

pub fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => walk_files(&p, out),
                Ok(t) if t.is_file() => out.push(p),
                _ => {}
            }
        }
    }
}

/// Jako `walk_files`, ale rovnou s velikostí souboru. Ve Windows ji vrací už výpis složky,
/// takže se nemusí otevírat každý soubor zvlášť (to bylo dřív nejpomalejší místo analýzy).
pub fn walk_files_sized(dir: &Path, out: &mut Vec<(PathBuf, u64)>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => walk_files_sized(&e.path(), out),
                Ok(t) if t.is_file() => {
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push((e.path(), size));
                }
                _ => {}
            }
        }
    }
}

/// Počet vláken pro práci s diskem: polovina logických jader, 2 až 8.
/// Vlákna většinou čekají na disk, takže procesor tím vytížený nebude.
pub fn io_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).div_ceil(2).clamp(2, 8)
}

/// Projde několik složek paralelně (výpisy souborů s velikostmi).
fn walk_many(dirs: Vec<PathBuf>, progress: Progress, from: f32, to: f32) -> HashMap<PathBuf, Vec<(PathBuf, u64)>> {
    let total = dirs.len().max(1);
    let threads = io_threads().min(total);
    let done = AtomicUsize::new(0);
    let parts: Vec<Vec<(PathBuf, Vec<(PathBuf, u64)>)>> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let dirs = &dirs;
                let done = &done;
                sc.spawn(move || {
                    let mut out = Vec::new();
                    for d in dirs.iter().skip(t).step_by(threads) {
                        let mut files = Vec::new();
                        walk_files_sized(d, &mut files);
                        out.push((d.clone(), files));
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if n % 4 == 0 || n == total {
                            progress(
                                &trf!("Indexuji složky v Assets: {n} / {total}", "Indexing folders in Assets: {n} / {total}"),
                                from + (to - from) * n as f32 / total as f32,
                            );
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    parts.into_iter().flatten().collect()
}

fn ap_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && ext_lc(&p) == "ap" {
                v.push(p);
            }
        }
    }
    v
}

// ---------------------------------------------------------------------------
// Sběr odkazů
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct RefSet {
    /// klíč -> (Poskytovatel, Produkt, množina BlueprintID)
    pub map: HashMap<Key, (String, String, BTreeSet<String>)>,
}

impl RefSet {
    pub fn add(&mut self, prov: &str, prod: &str, bp: Option<&str>) {
        let (prov, prod) = (prov.trim(), prod.trim());
        if prov.is_empty() || prod.is_empty() {
            return;
        }
        let e = self
            .map
            .entry(key(prov, prod))
            .or_insert_with(|| (prov.to_string(), prod.to_string(), BTreeSet::new()));
        if let Some(bp) = bp {
            let n = norm_path(bp);
            if !n.is_empty() {
                e.2.insert(n);
            }
        }
    }

    pub fn merge(&mut self, o: RefSet) {
        for (k, (p, q, b)) in o.map {
            self.map.entry(k).or_insert_with(|| (p, q, BTreeSet::new())).2.extend(b);
        }
    }
}

/// Sbírá trojice Provider / Product / BlueprintID (a volitelně i cesty k souborům).
/// Prázdný Provider/Product v blueprintu znamená „stejný produkt jako tento blueprint“.
struct Collector<'a> {
    def_prov: String,
    def_prod: String,
    prov: String,
    prod: String,
    out: &'a mut RefSet,
    /// (název pole, text)
    paths: Option<&'a mut Vec<(String, String)>>,
}

impl Visitor for Collector<'_> {
    fn value(&mut self, name: &str, text: Option<&str>) {
        let Some(t) = text else { return };
        match name {
            "Provider" => {
                self.prov = if t.trim().is_empty() { self.def_prov.clone() } else { t.to_string() };
            }
            "Product" => {
                self.prod = if t.trim().is_empty() { self.def_prod.clone() } else { t.to_string() };
                self.out.add(&self.prov, &self.prod, None);
            }
            "BlueprintID" if !t.trim().is_empty() => {
                let (p, q) = (self.prov.clone(), self.prod.clone());
                self.out.add(&p, &q, Some(t));
            }
            _ => {
                if let Some(p) = self.paths.as_mut() {
                    if looks_like_path(t) {
                        p.push((name.to_string(), t.to_string()));
                    }
                }
            }
        }
    }
}

pub fn parse_refs(
    data: &[u8],
    def_prov: &str,
    def_prod: &str,
    out: &mut RefSet,
    paths: Option<&mut Vec<(String, String)>>,
) -> Result<(), String> {
    let mut c = Collector {
        def_prov: def_prov.into(),
        def_prod: def_prod.into(),
        prov: def_prov.into(),
        prod: def_prod.into(),
        out,
        paths,
    };
    if serz::is_serz(data) {
        serz::walk(data, &mut c)
    } else {
        let t = xml::decode_text(data);
        if t.trim_start().starts_with('<') {
            xml::walk(&t, &mut c);
            Ok(())
        } else if data.is_empty() {
            Err(tr!("prázdný soubor (0 bajtů) – chyba v datech trati", "empty file (0 bytes) – error in the route data").into())
        } else {
            Err(tr!("neznámý formát souboru (není SERZ ani XML)", "unknown file format (neither SERZ nor XML)").into())
        }
    }
}

// ---------------------------------------------------------------------------
// Tratě
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct RouteInfo {
    pub guid: String,
    pub dir: PathBuf,
    pub name: String,
    /// Oficiální / DLC trať (archiv .ap nebo GUID ve tvaru DTG) – trať samotná se nekopíruje.
    pub official: bool,
}

#[derive(Default)]
struct NameVisitor {
    depth: usize,
    english: Option<String>,
    first: Option<String>,
}

impl Visitor for NameVisitor {
    fn open(&mut self, name: &str) {
        if self.depth > 0 || name == "DisplayName" {
            self.depth += 1;
        }
    }
    fn close(&mut self, _name: &str) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }
    fn value(&mut self, name: &str, text: Option<&str>) {
        let Some(t) = text.map(str::trim) else { return };
        if self.depth == 0 || t.is_empty() || name == "Key" {
            return;
        }
        if name == "English" && self.english.is_none() {
            self.english = Some(t.to_string());
        } else if self.first.is_none() {
            self.first = Some(t.to_string());
        }
    }
}

pub fn route_name(data: &[u8]) -> Option<String> {
    let mut v = NameVisitor::default();
    if serz::is_serz(data) {
        let _ = serz::walk(data, &mut v);
    } else {
        xml::walk(&xml::decode_text(data), &mut v);
    }
    v.english.or(v.first)
}

fn read_from_aps(aps: &[PathBuf], entry_lc: &str) -> Option<Vec<u8>> {
    for ap in aps {
        let Ok(f) = File::open(ap) else { continue };
        let Ok(mut z) = zip::ZipArchive::new(f) else { continue };
        for i in 0..z.len() {
            let Ok(mut e) = z.by_index(i) else { continue };
            if norm_path(e.name()) == entry_lc {
                let mut buf = Vec::new();
                if e.read_to_end(&mut buf).is_ok() {
                    return Some(buf);
                }
            }
        }
    }
    None
}

pub fn list_routes(rw: &Path) -> Vec<RouteInfo> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(rw.join("Content").join("Routes")) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let guid = e.file_name().to_string_lossy().to_string();
        let aps = ap_files_in(&dir);
        let props = dir.join("RouteProperties.xml");
        let data = if props.is_file() {
            fs::read(&props).ok()
        } else {
            read_from_aps(&aps, "routeproperties.xml")
        };
        let Some(data) = data else { continue };
        let name = route_name(&data).unwrap_or_else(|| guid.clone());
        out.push(RouteInfo {
            official: !aps.is_empty() || dlc::is_official_route_guid(&guid),
            guid,
            dir,
            name,
        });
    }
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

/// Najde instalaci RailWorks (výchozí Steam + knihovny z libraryfolders.vdf).
pub fn detect_railworks() -> Option<PathBuf> {
    let mut steam_roots = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ];
    for d in b'C'..=b'H' {
        steam_roots.push(PathBuf::from(format!("{}:\\SteamLibrary", d as char)));
        steam_roots.push(PathBuf::from(format!("{}:\\Steam", d as char)));
    }
    let mut libs = steam_roots.clone();
    for root in &steam_roots {
        if let Ok(t) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            for line in t.lines() {
                let l = line.trim();
                if let Some(rest) = l.strip_prefix("\"path\"") {
                    let v = rest.trim().trim_matches('"').replace("\\\\", "\\");
                    libs.push(PathBuf::from(v));
                }
            }
        }
    }
    libs.into_iter()
        .map(|l| l.join("steamapps").join("common").join("RailWorks"))
        .find(|p| p.join("Assets").is_dir() && p.join("Content").is_dir())
}

// ---------------------------------------------------------------------------
// Analýza
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Status {
    /// Bude zkopírováno.
    Copy,
    /// Uživatel ji nechce kopírovat (např. neveřejné objekty).
    Excluded,
    /// Archiv .ap – pravděpodobně DLC, nekopíruje se (uživatel může potvrdit freeware).
    SuspectedDlc,
    /// Na seznamu DLC / oficiální obsah – nikdy se nekopíruje.
    KnownDlc,
    /// Trať složku používá, ale v Assets není.
    NotInstalled,
    /// Složka je jen zmíněná (např. v seznamu balíčků scénáře), žádný objekt z ní se nepoužívá.
    Unused,
}

#[derive(Clone, Debug)]
pub struct ProductEntry {
    pub provider: String,
    pub product: String,
    pub dir: Option<PathBuf>,
    /// Archivy .ap ve složce poskytovatele, které obsahují tento produkt.
    pub provider_aps: Vec<PathBuf>,
    /// Archivy .ap uvnitř složky produktu (relativní cesty).
    pub product_aps: Vec<(String, u64)>,
    pub known_dlc: Option<String>,
    pub has_ap: bool,
    pub confirmed_free: bool,
    /// Uživatel ji vyřadil z kopírování (zapamatováno v vynechane_slozky.txt).
    pub excluded: bool,
    /// Používá ji přímo trať (jinak jen jako závislost jiného objektu).
    pub direct: bool,
    pub blueprints: BTreeSet<String>,
    pub missing: Vec<String>,
    /// Objekty, které na disku jsou, ale chybí jim soubor, na který odkazují
    /// (textura modelu nebo průřezu, geometrie): blueprint -> chybějící odkazy.
    pub incomplete: BTreeMap<String, Vec<String>>,
    /// Položka přehledu všech složek v Assets (bez trati) – bere se jako používaná.
    pub listed: bool,
    /// Proč se složka kopíruje, když ji trať nepoužívá přímo: složka objektu, který ji
    /// potřebuje („Tvůrce\Složka“) -> příklady takových objektů (nanejvýš 3).
    pub used_by: BTreeMap<String, BTreeSet<String>>,
    /// Celá složka.
    pub files: u64,
    pub bytes: u64,
    /// Jen soubory potřebné pro použité objekty (relativní cesta -> velikost).
    pub needed: BTreeMap<String, u64>,
}

impl ProductEntry {
    pub fn installed(&self) -> bool {
        self.dir.is_some() || !self.provider_aps.is_empty()
    }
    pub fn status(&self) -> Status {
        if self.known_dlc.is_some() {
            Status::KnownDlc
        } else if !self.installed() {
            Status::NotInstalled
        } else if self.blueprints.is_empty() && !self.listed {
            Status::Unused
        } else if !self.listed && self.missing.len() == self.blueprints.len() && self.needed.is_empty() {
            // složka existuje, ale žádný z použitých objektů v ní není (ani v archivech .ap –
            // ty by se jinak kopírovaly celé, i když z nich nic není potřeba)
            Status::NotInstalled
        } else if self.excluded {
            Status::Excluded
        } else if self.has_ap && !self.confirmed_free {
            Status::SuspectedDlc
        } else {
            Status::Copy
        }
    }
    pub fn rel(&self) -> String {
        format!("Assets\\{}\\{}", self.provider, self.product)
    }
    /// „Tvůrce\Složka“
    pub fn rel_short(&self) -> String {
        format!("{}\\{}", self.provider, self.product)
    }
    /// Počet a velikost souborů, které se zkopírují v daném režimu.
    pub fn export_size(&self, only_needed: bool) -> (u64, u64) {
        // v přehledu všech složek není trať, podle které by se vybíraly potřebné soubory –
        // ukazuje se celá složka
        if !only_needed || self.listed {
            return (self.files, self.bytes);
        }
        let mut f = self.needed.len() as u64;
        let mut b: u64 = self.needed.values().sum();
        for (_, s) in &self.product_aps {
            f += 1;
            b += s;
        }
        for ap in &self.provider_aps {
            f += 1;
            b += ap.metadata().map(|m| m.len()).unwrap_or(0);
        }
        (f, b)
    }
}

#[derive(Clone, Debug)]
pub struct Analysis {
    pub railworks: PathBuf,
    pub route: RouteInfo,
    /// Analyzované tratě (jedna, nebo víc při hromadném zpracování; prázdné u seznamu z jiného PC).
    pub routes: Vec<RouteInfo>,
    pub scope: Scope,
    pub products: Vec<ProductEntry>,
    pub route_files_scanned: usize,
    pub blueprints_scanned: usize,
    pub parse_errors: Vec<(String, String)>,
    /// Some = analýza podle importovaného seznamu chybějících objektů (doplnění pro jiné PC).
    pub from_list: Option<ListSource>,
    /// Přehled všech složek v Assets (bez trati) – jen pro nastavení, co se kopíruje.
    pub overview: bool,
}

impl Analysis {
    pub fn sort(&mut self) {
        self.products.sort_by(|a, b| {
            (a.status(), a.provider.to_lowercase(), a.product.to_lowercase())
                .cmp(&(b.status(), b.provider.to_lowercase(), b.product.to_lowercase()))
        });
    }
}

#[derive(Default)]
struct ProdIndex {
    /// lc relativní cesta -> (skutečná relativní cesta, velikost)
    files: HashMap<String, (String, u64)>,
    /// lc cesta bez přípony -> lc cesty souborů
    stems: HashMap<String, Vec<String>>,
}

/// Blueprint, ze kterého se k souboru došlo (komu chybí jeho závislosti).
type Origin = (Key, String);

enum Item {
    Bp(Key, String),
    File(Key, String, Origin),
}

/// Je nedohledaný odkaz soubor, bez kterého objekt nebude ve hře v pořádku?
/// Počítají se jen textury modelů a průřezů a geometrie z blueprintů. Pojmenované sady
/// textur v blueprintech, prázdné sloty „[00]“ a popisky ovladačů nejsou soubory.
fn required_dep(source: &str, raw: &str) -> bool {
    let (_, src_ext) = split_ext(source);
    let r = clean_ref(raw);
    let leaf_raw = norm_path(raw);
    let leaf_raw = leaf_raw.rsplit('\\').next().unwrap_or("");
    let leaf = r.rsplit('\\').next().unwrap_or("");
    let (_, ext) = split_ext(leaf);
    match src_ext.to_lowercase().as_str() {
        "geopcdx" | "xsec" => {
            let named_tex = leaf_raw.starts_with('[') && !leaf.is_empty();
            named_tex || matches!(ext, "ace" | "dds" | "tga" | "png" | "tgpcdx")
        }
        "bin" | "xml" => matches!(ext, "igs" | "geopcdx" | "xsec"),
        _ => false,
    }
}

/// Pole s texturou povrchu země (`BaseTextureName`, `BaseWinterTextureName`…).
fn is_terrain_texture(field: &str) -> bool {
    field.starts_with("Base") && field.ends_with("TextureName")
}

/// Pole blueprintu, bez jejichž souboru objekt nebude ve hře v pořádku -> přípony, které
/// hra potřebuje. V `.bin` odkazy příponu nemají, takže se to podle textu poznat nedá.
fn required_exts(field: &str) -> Option<&'static [&'static str]> {
    match field {
        "GeometryID" | "InteriorGeometryID" => Some(&["geopcdx"]),
        "CrossSectionID" | "CrossSectionCapID" => Some(&["xsec"]),
        f if is_terrain_texture(f) => Some(&["tgpcdx"]),
        _ => None,
    }
}

/// Textura země může být rozdělená na díly „název_A“ až „název_H“ (hra je střídá, aby se
/// povrch neopakoval). Blueprint uvádí jen „název“.
fn terrain_tiles(raw: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, ext) = split_ext(raw);
    let stem = if PATH_EXTS.contains(&ext.to_lowercase().as_str()) { stem } else { raw };
    ('a'..='h').map(move |c| format!("{stem}_{c}"))
}

struct Ctx<'a> {
    assets: PathBuf,
    /// provider lc -> (skutečný název, produkt lc -> skutečný název)
    index: HashMap<String, (String, HashMap<String, String>)>,
    rules: &'a Rules,
    wl: &'a Whitelist,
    products: HashMap<Key, ProductEntry>,
    files: HashMap<Key, ProdIndex>,
    /// produkt -> (cesta v produktu lc -> (archiv, index položky))
    ap_entries: HashMap<Key, HashMap<String, (PathBuf, usize)>>,
    open_aps: HashMap<PathBuf, zip::ZipArchive<File>>,
    parsed: HashSet<(Key, String)>,
    queue: VecDeque<Item>,
    errors: Vec<(String, String)>,
    /// Předem (paralelně) načtené výpisy složek produktů.
    prefetched: HashMap<PathBuf, Vec<(PathBuf, u64)>>,
    /// Zaznamenávat graf odkazů (kvůli zjištění, které tratě složku používají).
    track: bool,
    /// Uzly grafu: (složka, blueprint nebo soubor, je soubor) -> číslo uzlu.
    nodes: HashMap<(Key, String, bool), u32>,
    node_prod: Vec<Key>,
    edges: Vec<Vec<u32>>,
}

/// Obsahuje archiv .ap něco pod cestou `under` (malými písmeny, s „\“ na konci)?
/// Čte se jen seznam souborů v archivu, ne jejich obsah.
fn ap_contains(ap: &Path, under: &str) -> bool {
    File::open(ap)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some_and(|z| z.file_names().any(|n| norm_path(n).starts_with(under)))
}

fn list_dirs(dir: &Path) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let n = e.file_name().to_string_lossy().to_string();
                m.insert(n.to_lowercase(), n);
            }
        }
    }
    m
}

/// Soubory, ve kterých se hledají další odkazy. `.XSec` (průřez tunelu, náspu,
/// zdi…) je SERZ a odkazuje na své textury – bez něj by loftové objekty přišly bez textur.
const PARSEABLE: &[&str] = &["bin", "xml", "geopcdx", "xsec", "proxybin"];

impl<'a> Ctx<'a> {
    fn new(assets: PathBuf, rules: &'a Rules, wl: &'a Whitelist) -> Self {
        let mut index = HashMap::new();
        for (lc, actual) in list_dirs(&assets) {
            let prods = list_dirs(&assets.join(&actual));
            index.insert(lc, (actual, prods));
        }
        Ctx {
            assets,
            index,
            rules,
            wl,
            products: HashMap::new(),
            files: HashMap::new(),
            ap_entries: HashMap::new(),
            open_aps: HashMap::new(),
            parsed: HashSet::new(),
            queue: VecDeque::new(),
            errors: Vec::new(),
            prefetched: HashMap::new(),
            track: false,
            nodes: HashMap::new(),
            node_prod: Vec::new(),
            edges: Vec::new(),
        }
    }

    fn node(&mut self, k: &Key, s: &str, file: bool) -> u32 {
        let id = (k.clone(), s.to_string(), file);
        if let Some(&n) = self.nodes.get(&id) {
            return n;
        }
        let n = self.node_prod.len() as u32;
        self.nodes.insert(id, n);
        self.node_prod.push(k.clone());
        self.edges.push(Vec::new());
        n
    }

    /// Zapíše, že složku `k2` potřebuje objekt `origin` (z jiné složky).
    fn note_use(&mut self, k2: &Key, origin: &Origin) {
        if *k2 == origin.0 {
            return;
        }
        let name = self.products[&origin.0].rel_short();
        let e = self.products.get_mut(k2).unwrap();
        let set = e.used_by.entry(name).or_default();
        if set.len() < 3 {
            set.insert(origin.1.clone());
        }
    }

    /// Skutečná složka produktu v Assets (bez ohledu na velikost písmen), pokud existuje.
    fn product_dir(&self, prov: &str, prod: &str) -> Option<PathBuf> {
        let k = key(prov, prod);
        let (pa, prods) = self.index.get(&k.0)?;
        prods.get(&k.1).map(|qa| self.assets.join(pa).join(qa))
    }

    fn index_ap(&mut self, k: &Key, ap: &Path, prefix: &str, only_under: Option<&str>) -> bool {
        let z = match File::open(ap).map_err(|e| e.to_string()).and_then(|f| {
            zip::ZipArchive::new(f).map_err(|e| e.to_string())
        }) {
            Ok(z) => z,
            Err(e) => {
                self.errors.push((ap.display().to_string(), e));
                return false;
            }
        };
        let mut found = false;
        let map = self.ap_entries.entry(k.clone()).or_default();
        for (i, name) in z.file_names().enumerate() {
            let mut n = norm_path(name);
            if let Some(under) = only_under {
                match n.strip_prefix(under) {
                    Some(r) => n = r.to_string(),
                    None => continue,
                }
            }
            found = true;
            let full = if prefix.is_empty() { n } else { format!("{prefix}\\{n}") };
            // mezera před příponou (`model .GeoPcDx`) – v odkazech se ořezává
            let (stem, ext) = split_ext(&full);
            if stem.ends_with(' ') {
                map.insert(format!("{}.{ext}", stem.trim_end()), (ap.to_path_buf(), i));
            }
            map.insert(full, (ap.to_path_buf(), i));
        }
        found
    }

    fn ensure(&mut self, prov: &str, prod: &str, direct: bool) -> Key {
        let k = key(prov, prod);
        if !self.products.contains_key(&k) {
            let e = self.build(&k, prov, prod);
            self.products.insert(k.clone(), e);
        }
        if direct {
            self.products.get_mut(&k).unwrap().direct = true;
        }
        k
    }

    fn build(&mut self, k: &Key, prov: &str, prod: &str) -> ProductEntry {
        let mut provider = prov.trim().to_string();
        let mut product = prod.trim().to_string();
        let mut dir = None;
        let mut prov_dir = None;
        if let Some((pa, prods)) = self.index.get(&k.0) {
            provider = pa.clone();
            prov_dir = Some(self.assets.join(pa));
            if let Some(qa) = prods.get(&k.1) {
                product = qa.clone();
                dir = Some(self.assets.join(pa).join(qa));
            }
        }
        let known_dlc = self.rules.matches(&provider, &product);
        let mut e = ProductEntry {
            confirmed_free: self.wl.contains(&provider, &product),
            provider,
            product,
            dir: dir.clone(),
            provider_aps: Vec::new(),
            product_aps: Vec::new(),
            known_dlc,
            has_ap: false,
            excluded: false,
            direct: false,
            blueprints: BTreeSet::new(),
            missing: Vec::new(),
            files: 0,
            bytes: 0,
            needed: BTreeMap::new(),
            incomplete: BTreeMap::new(),
            listed: false,
            used_by: BTreeMap::new(),
        };
        if e.known_dlc.is_some() {
            // DLC se vůbec neprochází ani nečte. Jen se zjistí, jestli je nainstalované
            // (může ležet i v archivu .ap tvůrce) – kvůli přehledu „DLC, které nemáte“.
            if dir.is_none() {
                if let Some(pd) = &prov_dir {
                    let under = format!("{}\\", k.1);
                    if let Some(ap) = ap_files_in(pd).into_iter().find(|ap| ap_contains(ap, &under)) {
                        e.provider_aps.push(ap);
                    }
                }
            }
            return e;
        }
        if let Some(d) = &dir {
            let files = match self.prefetched.remove(d) {
                Some(f) => f,
                None => {
                    let mut f = Vec::new();
                    walk_files_sized(d, &mut f);
                    f
                }
            };
            let mut idx = ProdIndex::default();
            for (f, size) in &files {
                let (f, size) = (f, *size);
                e.files += 1;
                e.bytes += size;
                let rel = f.strip_prefix(d).unwrap().to_string_lossy().to_string();
                let lc = rel.to_lowercase();
                if ext_lc(f) == "ap" {
                    e.has_ap = true;
                    e.product_aps.push((rel.clone(), size));
                    self.index_ap(k, f, parent_of(&lc), None);
                }
                let (stem, _) = split_ext(&lc);
                idx.stems.entry(stem.trim_end().to_string()).or_default().push(lc.clone());
                idx.files.insert(lc, (rel, size));
            }
            self.files.insert(k.clone(), idx);
        }
        if let Some(pd) = prov_dir {
            let under = format!("{}\\", k.1);
            for ap in ap_files_in(&pd) {
                if self.index_ap(k, &ap, "", Some(&under)) {
                    e.has_ap = true;
                    e.bytes += ap.metadata().map(|m| m.len()).unwrap_or(0);
                    e.files += 1;
                    e.provider_aps.push(ap);
                }
            }
        }
        e
    }

    /// Načte blueprint (volně ležící nebo z archivu .ap). Vrátí data a lc cestu volného souboru.
    fn read_bp(&mut self, k: &Key, bp: &str) -> Option<(Vec<u8>, Option<String>)> {
        let mut cands = Vec::new();
        if let Some(stem) = bp.strip_suffix(".xml") {
            cands.push(format!("{stem}.bin"));
        }
        cands.push(bp.to_string());
        if let (Some(idx), Some(d)) = (self.files.get(k), &self.products[k].dir) {
            for c in &cands {
                if let Some((rel, _)) = idx.files.get(c) {
                    return fs::read(d.join(rel)).ok().map(|b| (b, Some(c.clone())));
                }
            }
        }
        let map = self.ap_entries.get(k)?;
        for c in &cands {
            if let Some((ap, i)) = map.get(c) {
                if !self.open_aps.contains_key(ap) {
                    let z = File::open(ap).ok().and_then(|f| zip::ZipArchive::new(f).ok())?;
                    self.open_aps.insert(ap.clone(), z);
                }
                let z = self.open_aps.get_mut(ap)?;
                let mut f = z.by_index(*i).ok()?;
                let mut buf = Vec::new();
                f.read_to_end(&mut buf).ok()?;
                return Some((buf, None));
            }
        }
        None
    }

    /// Označí soubor (a soubory se stejným jménem, jiné přípony) jako potřebný.
    fn mark_needed(&mut self, k: &Key, lc_rel: &str) {
        let Some(idx) = self.files.get(k) else { return };
        let (stem, _) = split_ext(lc_rel);
        let mut add: Vec<(String, u64)> = Vec::new();
        if let Some((rel, s)) = idx.files.get(lc_rel) {
            add.push((rel.clone(), *s));
        }
        if let Some(sib) = idx.stems.get(stem.trim_end()) {
            for lc in sib {
                if let Some((rel, s)) = idx.files.get(lc) {
                    add.push((rel.clone(), *s));
                }
            }
        }
        if let Some(e) = self.products.get_mut(k) {
            for (rel, s) in add {
                e.needed.insert(rel, s);
            }
        }
    }

    fn lookup(&self, k: &Key, rel: &str) -> Vec<String> {
        let Some(idx) = self.files.get(k) else { return Vec::new() };
        let (stem, ext) = split_ext(rel);
        let variants: Vec<String> = match ext {
            "igs" => vec![format!("{stem}.geopcdx")],
            "ace" | "dds" | "tga" | "png" | "bmp" => vec![format!("{stem}.tgpcdx"), rel.to_string()],
            "xml" => vec![format!("{stem}.bin"), rel.to_string()],
            "lua" => vec![format!("{stem}.out"), rel.to_string()],
            "wav" => vec![rel.to_string(), format!("{stem}.dav")],
            "" => return idx.stems.get(rel).cloned().unwrap_or_default(),
            _ => vec![rel.to_string()],
        };
        let found: Vec<String> = variants.into_iter().filter(|v| idx.files.contains_key(v)).collect();
        if found.is_empty() && !ext.is_empty() && !PATH_EXTS.contains(&ext) {
            // „přípona“ byla jen tečka v názvu – zkus soubory se stejným jménem
            return idx.stems.get(rel).cloned().unwrap_or_default();
        }
        found
    }

    /// Cesty, na které může ukazovat textová hodnota (relativně ke složce souboru,
    /// k produktu nebo k Assets).
    fn candidates(&mut self, k: &Key, base_dir: &str, raw: &str) -> Vec<(Key, String)> {
        let s = clean_ref(raw);
        if s.is_empty() {
            return Vec::new();
        }
        let mut cands: Vec<(Key, String)> = Vec::new();
        if let Some(j) = join_norm(base_dir, &s) {
            cands.push((k.clone(), j));
        }
        if let Some(j) = join_norm("", &s) {
            cands.push((k.clone(), j));
        }
        // Cesta od Assets: buď přímo „Poskytovatel\Produkt\…“, nebo relativní s „..“,
        // která vede ze složky produktu ven do jiného produktu
        // (např. „..\..\..\..\josef72\addon\scenery\…\[00]okno“).
        let mut abs = vec![s.clone()];
        if s.starts_with("..") {
            let e = &self.products[k];
            let here = format!("{}\\{}\\{}", e.provider, e.product, base_dir).to_lowercase();
            if let Some(j) = join_norm(&here, &s) {
                abs.insert(0, j);
            }
        }
        for a in abs {
            let comps: Vec<&str> = a.splitn(3, '\\').collect();
            if comps.len() != 3 {
                continue;
            }
            let found = self
                .index
                .get(comps[0])
                .and_then(|(pa, prods)| prods.get(comps[1]).map(|qa| (pa.clone(), qa.clone())));
            if let Some((pa, qa)) = found {
                let k3 = self.ensure(&pa, &qa, false);
                if let Some(j) = join_norm("", comps[2]) {
                    cands.push((k3, j));
                }
            }
        }
        cands
    }

    /// Najde soubor, na který ukazuje textová hodnota.
    fn resolve(&mut self, k: &Key, base_dir: &str, raw: &str) -> Vec<(Key, String)> {
        for (kk, rel) in self.candidates(k, base_dir, raw) {
            let hits = self.lookup(&kk, &rel);
            if !hits.is_empty() {
                return hits.into_iter().map(|h| (kk.clone(), h)).collect();
            }
        }
        Vec::new()
    }

    /// Leží odkazovaný soubor v archivu .ap? (Ten se kopíruje celý, takže soubor nechybí.)
    fn in_ap(&mut self, k: &Key, base_dir: &str, raw: &str, exts: &[&str]) -> bool {
        self.candidates(k, base_dir, raw).into_iter().any(|(kk, rel)| {
            let Some(map) = self.ap_entries.get(&kk) else { return false };
            let (stem, ext) = split_ext(&rel);
            let stem = if PATH_EXTS.contains(&ext) { stem } else { rel.as_str() };
            map.contains_key(&rel) || exts.iter().any(|e| map.contains_key(&format!("{stem}.{e}")))
        })
    }

    /// Zpracuje obsah souboru: odkazy na blueprinty + cesty k dalším souborům.
    #[allow(clippy::too_many_arguments)]
    fn process(&mut self, k: &Key, base_dir: &str, data: &[u8], label: &str, report: bool, origin: &Origin, cur: Option<u32>) {
        let (prov, prod) = {
            let e = &self.products[k];
            (e.provider.clone(), e.product.clone())
        };
        let mut local = RefSet::default();
        let mut paths = Vec::new();
        if let Err(e) = parse_refs(data, &prov, &prod, &mut local, Some(&mut paths)) {
            if report {
                self.errors.push((format!("Assets\\{prov}\\{prod}\\{label}"), e));
            }
        }
        for (_, (p2, q2, bps2)) in local.map {
            let k2 = self.ensure(&p2, &q2, false);
            self.note_use(&k2, origin);
            if let Some(c) = cur {
                for b in &bps2 {
                    let n = self.node(&k2, b, false);
                    self.edges[c as usize].push(n);
                }
            }
            let e2 = self.products.get_mut(&k2).unwrap();
            for b in bps2 {
                if e2.blueprints.insert(b.clone()) {
                    self.queue.push_back(Item::Bp(k2.clone(), b));
                }
            }
        }
        for (field, p) in paths {
            let mut hits = self.resolve(k, base_dir, &p);
            let mut names = vec![p.clone()];
            if is_terrain_texture(&field) {
                for tile in terrain_tiles(&p) {
                    hits.extend(self.resolve(k, base_dir, &tile));
                    names.push(tile);
                }
            }
            // Jen u objektu, který čte hra. Vedlejší zdrojový .xml (stejné jméno jako .bin) může
            // mít staré odkazy.
            let wanted = if report { required_exts(&field) } else { None };
            let lacking = match wanted {
                // stejnojmenný soubor jiného typu (např. blueprint vedle modelu) nestačí
                Some(exts) => {
                    !clean_ref(&p).rsplit('\\').next().unwrap_or("").is_empty()
                        && !hits.iter().any(|(_, h)| exts.contains(&split_ext(h).1))
                }
                None => hits.is_empty() && required_dep(label, &p),
            };
            let exts = wanted.unwrap_or(&["tgpcdx", "geopcdx", "xsec"]);
            if lacking && !self.points_to_dlc(&p) && !names.iter().any(|n| self.in_ap(k, base_dir, n, exts)) {
                let e = self.products.get_mut(&origin.0).unwrap();
                let list = e.incomplete.entry(origin.1.clone()).or_default();
                let p = clean_ref(&p);
                if !list.contains(&p) {
                    list.push(p);
                }
            }
            for (k2, rel2) in hits {
                self.note_use(&k2, origin);
                if let Some(c) = cur {
                    let n = self.node(&k2, &rel2, true);
                    self.edges[c as usize].push(n);
                }
                self.mark_needed(&k2, &rel2);
                let (_, ext) = split_ext(&rel2);
                if PARSEABLE.contains(&ext) && self.parsed.insert((k2.clone(), rel2.clone())) {
                    self.queue.push_back(Item::File(k2, rel2, origin.clone()));
                }
            }
        }
    }

    /// Vede odkaz „Poskytovatel\Produkt\…“ do DLC? (Ty se nepřenášejí, takže ani nehlásí.)
    fn points_to_dlc(&self, raw: &str) -> bool {
        let s = clean_ref(raw);
        let c: Vec<&str> = s.splitn(3, '\\').collect();
        c.len() == 3 && self.rules.matches(c[0], c[1]).is_some()
    }

    fn usable(&self, k: &Key) -> bool {
        let e = &self.products[k];
        e.known_dlc.is_none() && e.installed()
    }
}

fn scan_route_file(path: &Path, dir_rel: &str, scope: &Scope, out: &mut RefSet) -> Result<(), String> {
    if ext_lc(path) == "ap" {
        let f = File::open(path).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            let n = norm_path(e.name());
            if !(n.ends_with(".bin") || n.ends_with(".xml")) {
                continue;
            }
            // cesta položky relativně k trati (archiv může ležet i ve složce scénáře)
            let rel = if dir_rel.is_empty() { n.clone() } else { format!("{dir_rel}\\{n}") };
            if !scope.allows(&rel) {
                continue;
            }
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            let _ = parse_refs(&buf, "", "", out, None);
        }
        return Ok(());
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    parse_refs(&data, "", "", out, None)
}

/// Co se z trati čte.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// Celá trať (scenerie, sítě, terén) + volitelně scénáře.
    Route { include_scenarios: bool },
    /// Jen scénáře – tedy lokomotivy a vozy. `only` = (GUID, název) jednoho scénáře, None = všechny.
    Scenarios { only: Option<(String, String)> },
}

impl Scope {
    /// Patří soubor (relativní cesta v trati, malými písmeny, se zpětnými lomítky) do rozsahu?
    pub fn allows(&self, rel_lc: &str) -> bool {
        let in_scen = rel_lc.starts_with("scenarios\\");
        match self {
            Scope::Route { include_scenarios } => *include_scenarios || !in_scen,
            Scope::Scenarios { only: None } => in_scen,
            Scope::Scenarios { only: Some((g, _)) } => rel_lc.starts_with(&format!("scenarios\\{}\\", g.to_lowercase())),
        }
    }
    pub fn scenarios_only(&self) -> bool {
        matches!(self, Scope::Scenarios { .. })
    }
    pub fn describe(&self) -> String {
        match self {
            Scope::Route { include_scenarios: true } => tr!("celá trať včetně vozidel ze scénářů", "the whole route including rolling stock from scenarios").into(),
            Scope::Route { include_scenarios: false } => tr!("celá trať bez scénářů", "the whole route without scenarios").into(),
            Scope::Scenarios { only: None } => tr!("jen scénáře (lokomotivy a vozy), všechny", "scenarios only (locomotives and wagons), all").into(),
            Scope::Scenarios { only: Some((_, n)) } => trf!("jen scénář „{n}“ (lokomotivy a vozy)", "scenario “{n}” only (locomotives and wagons)"),
        }
    }
}

/// Scénáře trati: (GUID, název), seřazené podle názvu.
pub fn list_scenarios(route: &RouteInfo) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(route.dir.join("Scenarios")) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let guid = e.file_name().to_string_lossy().to_string();
        let props = dir.join("ScenarioProperties.xml");
        let data = if props.is_file() {
            fs::read(&props).ok()
        } else {
            read_from_aps(&ap_files_in(&dir), "scenarioproperties.xml")
        };
        let has_scenario = data.is_some() || dir.join("Scenario.bin").is_file();
        if !has_scenario {
            continue;
        }
        let name = data.and_then(|d| route_name(&d)).unwrap_or_else(|| guid.clone());
        out.push((guid, name));
    }
    out.sort_by_key(|(_, n)| n.to_lowercase());
    out
}

pub fn analyze(
    rw: &Path,
    route: &RouteInfo,
    scope: &Scope,
    rules: &Rules,
    wl: &Whitelist,
    progress: Progress,
) -> Result<Analysis, String> {
    let (refs, total, errors) = collect_route_refs(route, scope, progress)?;
    let mut a = resolve_refs(rw, route.clone(), scope.clone(), refs, total, errors, rules, wl, progress, None)?;
    a.routes = vec![route.clone()];
    Ok(a)
}

/// Více tratí najednou: odkazy všech tratí se sloučí, takže každý objekt je ve výsledku jen jednou.
/// Trať, která v daném rozsahu nemá nic ke čtení (např. bez scénářů), se přeskočí a zapíše do chyb.
pub fn analyze_many(
    rw: &Path,
    routes: &[RouteInfo],
    scope: &Scope,
    rules: &Rules,
    wl: &Whitelist,
    progress: Progress,
) -> Result<Analysis, String> {
    if routes.len() == 1 {
        return analyze(rw, &routes[0], scope, rules, wl, progress);
    }
    let n = routes.len();
    let mut refs = RefSet::default();
    let mut total = 0;
    let mut errors = Vec::new();
    let mut used = Vec::new();
    for (i, r) in routes.iter().enumerate() {
        let sub = |m: &str, f: f32| {
            progress(&format!("[{}/{n}] {}: {m}", i + 1, r.name), (i as f32 + f * 2.0) / n as f32 * 0.5)
        };
        match collect_route_refs(r, scope, &sub) {
            Ok((rs, t, e)) => {
                refs.merge(rs);
                total += t;
                errors.extend(e);
                used.push(r.clone());
            }
            Err(e) => errors.push((trf!("Trať {}", "Route {}", r.name), e)),
        }
    }
    if used.is_empty() {
        return Err(tr!("Žádná z vybraných tratí nemá v tomto rozsahu co číst.", "None of the selected routes has anything to read in this scope.").into());
    }
    let combined = RouteInfo {
        guid: String::new(),
        dir: PathBuf::new(),
        name: trf!("Více tratí ({})", "Several routes ({})", used.len()),
        official: true, // přikládání tratí řeší export pro každou trať zvlášť
    };
    let mut a = resolve_refs(rw, combined, scope.clone(), refs, total, errors, rules, wl, progress, None)?;
    a.routes = used;
    Ok(a)
}

/// Fáze 1: přečte soubory jedné trati (v daném rozsahu) a posbírá odkazy na objekty.
#[allow(clippy::type_complexity)]
fn collect_route_refs(
    route: &RouteInfo,
    scope: &Scope,
    progress: Progress,
) -> Result<(RefSet, usize, Vec<(String, String)>), String> {
    progress(tr!("Hledám soubory trati…", "Looking for route files…"), 0.0);
    let mut all = Vec::new();
    walk_files(&route.dir, &mut all);
    // (soubor, jeho složka relativně k trati – pro filtrování položek uvnitř .ap)
    let files: Vec<(PathBuf, String)> = all
        .into_iter()
        .filter(|p| matches!(ext_lc(p).as_str(), "bin" | "xml" | "ap"))
        .filter_map(|p| {
            let rel = norm_path(&p.strip_prefix(&route.dir).ok()?.to_string_lossy());
            if ext_lc(&p) == "ap" || scope.allows(&rel) {
                Some((p, parent_of(&rel).to_string()))
            } else {
                None
            }
        })
        .collect();
    if files.is_empty() {
        return Err(if scope.scenarios_only() {
            tr!("Trať nemá žádné scénáře (nebo vybraný scénář nemá soubory).", "The route has no scenarios (or the selected scenario has no files).").into()
        } else {
            tr!("Ve složce trati nejsou žádné čitelné soubory.", "There are no readable files in the route folder.").into()
        });
    }

    // 1) paralelní čtení souborů trati
    let total = files.len();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let done = AtomicUsize::new(0);
    let parts: Vec<(RefSet, Vec<(String, String)>)> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let files = &files;
                let done = &done;
                sc.spawn(move || {
                    let mut rs = RefSet::default();
                    let mut errs = Vec::new();
                    for (f, dir_rel) in files.iter().skip(t).step_by(threads) {
                        if let Err(e) = scan_route_file(f, dir_rel, scope, &mut rs) {
                            errs.push((f.display().to_string(), e));
                        }
                        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if d % 50 == 0 || d == total {
                            progress(
                                &trf!("Čtu soubory trati: {d} / {total}", "Reading route files: {d} / {total}"),
                                d as f32 / total as f32 * 0.5,
                            );
                        }
                    }
                    (rs, errs)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    let mut refs = RefSet::default();
    let mut errors = Vec::new();
    for (rs, e) in parts {
        refs.merge(rs);
        errors.extend(e);
    }
    Ok((refs, total, errors))
}

/// Odkud pochází seznam objektů, když se analyzuje podle importovaného seznamu z jiného PC.
#[derive(Clone, Debug)]
pub struct ListSource {
    pub created: String,
    pub app_version: String,
    pub objects: usize,
    pub scope_desc: String,
    /// Počet sloučených seznamů.
    pub lists: usize,
}

/// Názvy pro našeptávač: tvůrci („Kal000px“) a jejich složky („CS_addon\Kal000px“),
/// jak jsou zapsané v Assets. Čte se jen výpis dvou úrovní složek, je to rychlé.
pub fn asset_names(rw: &Path) -> Vec<String> {
    let assets = rw.join("Assets");
    let mut out = Vec::new();
    for (_, p) in list_dirs(&assets) {
        for (_, q) in list_dirs(&assets.join(&p)) {
            out.push(format!("{p}\\{q}"));
        }
        out.push(p);
    }
    out.sort_by_key(|s| s.to_lowercase());
    out
}

/// Přehled všech složek Assets\Tvůrce\Složka na tomto PC (bez trati): stav DLC, archivy .ap,
/// vynechání a velikost. Slouží k nastavení, co se má kopírovat (vynechání tvůrců apod.).
pub fn all_folders(rw: &Path, rules: &Rules, wl: &Whitelist, progress: Progress) -> Result<Analysis, String> {
    let assets = rw.join("Assets");
    if !assets.is_dir() {
        return Err(trf!("Složka {} neexistuje.", "The folder {} doesn't exist.", assets.display()));
    }
    progress(tr!("Hledám složky v Assets…", "Looking for folders in Assets…"), 0.02);
    let mut ctx = Ctx::new(assets, rules, wl);
    let mut pairs: Vec<(String, String)> = ctx
        .index
        .values()
        .flat_map(|(pa, prods)| prods.values().map(move |qa| (pa.clone(), qa.clone())))
        .collect();
    pairs.sort_by_key(|(p, q)| (p.to_lowercase(), q.to_lowercase()));
    // DLC se nečte vůbec; ostatní složky se vypíšou paralelně
    let dirs: Vec<PathBuf> = pairs
        .iter()
        .filter(|(p, q)| rules.matches(p, q).is_none())
        .filter_map(|(p, q)| ctx.product_dir(p, q))
        .collect();
    ctx.prefetched = walk_many(dirs, progress, 0.05, 0.9);
    let n = pairs.len().max(1);
    for (i, (p, q)) in pairs.iter().enumerate() {
        if i % 50 == 0 {
            progress(&trf!("Zpracovávám složky: {i} z {n}", "Processing folders: {i} of {n}"), 0.9 + 0.09 * i as f32 / n as f32);
        }
        let k = ctx.ensure(p, q, true);
        ctx.products.get_mut(&k).unwrap().listed = true;
    }
    let settings = dlc::Settings::load();
    let mut products: Vec<ProductEntry> = ctx.products.into_values().collect();
    for p in &mut products {
        p.excluded = settings.is_excluded(&p.provider, &p.product);
    }
    let mut a = Analysis {
        railworks: rw.to_path_buf(),
        route: RouteInfo {
            guid: String::new(),
            dir: PathBuf::new(),
            name: tr!("Všechny složky v Assets", "All folders in Assets").into(),
            official: true,
        },
        routes: Vec::new(),
        scope: Scope::Route { include_scenarios: false },
        products,
        route_files_scanned: 0,
        blueprints_scanned: 0,
        parse_errors: ctx.errors,
        from_list: None,
        overview: true,
    };
    a.sort();
    progress(tr!("Přehled dokončen.", "Overview finished."), 1.0);
    Ok(a)
}

/// Fáze 2: najde složky v Assets, projde objekty i jejich závislosti a soubory.
#[allow(clippy::too_many_arguments)]
/// Které nainstalované tratě (i se scénáři) používají jednotlivé složky v Assets – přímo
/// nebo jako závislost jiného objektu. Klíč = `key(tvůrce, složka)`, hodnota = názvy tratí.
pub fn route_usage(
    rw: &Path,
    rules: &Rules,
    wl: &Whitelist,
    progress: Progress,
) -> Result<HashMap<Key, Vec<String>>, String> {
    let routes = list_routes(rw);
    if routes.is_empty() {
        return Err(tr!("Nenašla se žádná trať.", "No route found.").into());
    }
    let scope = Scope::Route { include_scenarios: true };
    let n = routes.len();
    // přímé odkazy každé trati zvlášť (kvůli přiřazení), dohromady pro jeden průchod objekty
    let mut per_route: Vec<(String, Vec<(Key, Vec<String>)>)> = Vec::new();
    let mut all = RefSet::default();
    for (i, r) in routes.iter().enumerate() {
        let sub = |m: &str, f: f32| progress(&format!("[{}/{n}] {}: {m}", i + 1, r.name), (i as f32 + f * 2.0) / n as f32 * 0.5);
        let Ok((rs, _, _)) = collect_route_refs(r, &scope, &sub) else { continue };
        let direct = rs.map.values().map(|(p, q, bps)| (key(p, q), bps.iter().cloned().collect())).collect();
        per_route.push((r.name.clone(), direct));
        all.merge(rs);
    }
    progress(tr!("Procházím objekty všech tratí…", "Going through the objects of all routes…"), 0.5);
    let mut ctx = Ctx::new(rw.join("Assets"), rules, wl);
    ctx.track = true;
    let direct: Vec<_> = all.map.into_values().collect();
    let dirs: Vec<PathBuf> = direct
        .iter()
        .filter(|(p, q, _)| rules.matches(p, q).is_none())
        .filter_map(|(p, q, _)| ctx.product_dir(p, q))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    ctx.prefetched = walk_many(dirs, progress, 0.5, 0.65);
    for (p, q, bps) in direct {
        let k = ctx.ensure(&p, &q, true);
        let e = ctx.products.get_mut(&k).unwrap();
        for bp in bps {
            if e.blueprints.insert(bp.clone()) {
                ctx.queue.push_back(Item::Bp(k.clone(), bp));
            }
        }
    }
    run_queue(&mut ctx, progress);

    // pro každou trať: všechny složky dosažitelné z jejích objektů
    let mut out: HashMap<Key, Vec<String>> = HashMap::new();
    for (name, direct) in per_route {
        let mut prods: HashSet<Key> = HashSet::new();
        let mut seen = vec![false; ctx.node_prod.len()];
        let mut stack: Vec<u32> = Vec::new();
        for (k, bps) in &direct {
            prods.insert(k.clone());
            for b in bps {
                if let Some(&id) = ctx.nodes.get(&(k.clone(), b.clone(), false)) {
                    stack.push(id);
                }
            }
        }
        while let Some(id) = stack.pop() {
            if std::mem::replace(&mut seen[id as usize], true) {
                continue;
            }
            prods.insert(ctx.node_prod[id as usize].clone());
            stack.extend(ctx.edges[id as usize].iter().filter(|c| !seen[**c as usize]));
        }
        for k in prods {
            out.entry(k).or_default().push(name.clone());
        }
    }
    for v in out.values_mut() {
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup();
    }
    progress(tr!("Hotovo.", "Done."), 1.0);
    Ok(out)
}

/// Projde frontu objektů a souborů (i jejich závislostí). Vrátí počet přečtených objektů.
fn run_queue(ctx: &mut Ctx<'_>, progress: Progress) -> usize {
    let mut scanned = 0usize;
    let mut steps = 0usize;
    while let Some(item) = ctx.queue.pop_front() {
        steps += 1;
        if steps % 200 == 0 {
            progress(
                &trf!("Procházím objekty a jejich soubory: {scanned} objektů (ve frontě {})", "Going through objects and their files: {scanned} objects ({} queued)", ctx.queue.len()),
                0.65 + 0.33 * (steps as f32 / (steps + ctx.queue.len()) as f32),
            );
        }
        match item {
            Item::Bp(k, bp) => {
                if !ctx.usable(&k) {
                    continue;
                }
                scanned += 1;
                let Some((mut data, mut loose)) = ctx.read_bp(&k, &bp) else {
                    ctx.products.get_mut(&k).unwrap().missing.push(bp);
                    continue;
                };
                // Poškozený .bin? Zkus vedlejší .xml (stejný blueprint v textové podobě).
                struct Noop;
                impl Visitor for Noop {}
                if serz::is_serz(&data) && serz::walk(&data, &mut Noop).is_err() && bp.ends_with(".xml") {
                    let xml_path = ctx.products[&k].dir.as_ref().and_then(|d| {
                        ctx.files.get(&k).and_then(|i| i.files.get(&bp)).map(|(rel, _)| d.join(rel))
                    });
                    if let Some(x) = xml_path.and_then(|p| fs::read(p).ok()) {
                        data = x;
                        if let Some(rel) = &loose {
                            ctx.mark_needed(&k, rel);
                        }
                        loose = Some(bp.clone());
                    }
                }
                let base = match &loose {
                    Some(rel) => {
                        ctx.mark_needed(&k, rel);
                        ctx.parsed.insert((k.clone(), rel.clone()));
                        parent_of(rel).to_string()
                    }
                    None => parent_of(&bp).to_string(),
                };
                let origin = (k.clone(), bp.clone());
                let cur = if ctx.track { Some(ctx.node(&k, &bp, false)) } else { None };
                ctx.process(&k, &base, &data, &bp, true, &origin, cur);
            }
            Item::File(k, rel, origin) => {
                if !ctx.usable(&k) {
                    continue;
                }
                let path = {
                    let e = &ctx.products[&k];
                    match (&e.dir, ctx.files.get(&k).and_then(|i| i.files.get(&rel))) {
                        (Some(d), Some((actual, _))) => d.join(actual),
                        _ => continue,
                    }
                };
                let Ok(data) = fs::read(&path) else { continue };
                if !(serz::is_serz(&data) || rel.ends_with(".xml")) {
                    continue;
                }
                let base = parent_of(&rel).to_string();
                let cur = if ctx.track { Some(ctx.node(&k, &rel, true)) } else { None };
                ctx.process(&k, &base, &data, &rel, false, &origin, cur);
            }
        }
    }
    scanned
}

pub fn resolve_refs(
    rw: &Path,
    route: RouteInfo,
    scope: Scope,
    refs: RefSet,
    total: usize,
    mut errors: Vec<(String, String)>,
    rules: &Rules,
    wl: &Whitelist,
    progress: Progress,
    from_list: Option<ListSource>,
) -> Result<Analysis, String> {
    progress(tr!("Analyzuji složky v Assets…", "Analysing folders in Assets…"), 0.5);
    let mut ctx = Ctx::new(rw.join("Assets"), rules, wl);
    let direct: Vec<_> = refs.map.into_values().collect();
    // Výpisy složek, které trať přímo používá, načteme paralelně (DLC se nečte vůbec).
    let dirs: Vec<PathBuf> = direct
        .iter()
        .filter(|(p, q, _)| rules.matches(p, q).is_none())
        .filter_map(|(p, q, _)| ctx.product_dir(p, q))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    ctx.prefetched = walk_many(dirs, progress, 0.5, 0.65);
    for (p, q, bps) in direct {
        let k = ctx.ensure(&p, &q, true);
        let e = ctx.products.get_mut(&k).unwrap();
        for bp in bps {
            if e.blueprints.insert(bp.clone()) {
                ctx.queue.push_back(Item::Bp(k.clone(), bp));
            }
        }
    }

    let scanned = run_queue(&mut ctx, progress);

    errors.extend(ctx.errors);
    let mut a = Analysis {
        railworks: rw.to_path_buf(),
        route,
        routes: Vec::new(),
        scope,
        products: ctx.products.into_values().collect(),
        route_files_scanned: total,
        blueprints_scanned: scanned,
        parse_errors: errors,
        from_list,
        overview: false,
    };
    let settings = dlc::Settings::load();
    for p in &mut a.products {
        p.excluded = settings.is_excluded(&p.provider, &p.product);
    }
    a.sort();
    progress(tr!("Analýza dokončena.", "Analysis finished."), 1.0);
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mojibake_is_repaired() {
        // skutečné poškozené názvy z dat trati
        assert_eq!(fix_mojibake("Bujanovsk\u{FFFD}_portal_2"), "Bujanovský_portal_2");
        assert_eq!(fix_mojibake("straten\u{FFE1}.xml"), "stratená.xml");
        assert_eq!(fix_mojibake("zsr240076 \u{FF96} k\u{FFF3}pia.xml"), "zsr240076 – kópia.xml");
        assert_eq!(norm_path("Bujanovsk\u{FFFD}_portal_2\\X.xml"), "bujanovský_portal_2\\x.xml");
        // běžné názvy zůstanou beze změny
        assert!(matches!(fix_mojibake("Tunel\\tunel 2.xml"), std::borrow::Cow::Borrowed(_)));
        assert_eq!(fix_mojibake("Žluťoučký kůň"), "Žluťoučký kůň");
    }

    #[test]
    fn only_real_dependencies_count() {
        // textury modelů a průřezů ano
        assert!(required_dep("tunel\\tunel 2.xsec", "texturi\\[00]tunel_vechi"));
        assert!(required_dep("stromy\\derevo.geopcdx", "95d5609c.dds"));
        assert!(required_dep("x.geopcdx", "..\\..\\josef72\\addon\\texture\\[00]okno_1noc"));
        // prázdný slot, pojmenovaná sada textur z blueprintu, popisek ovladače ne
        assert!(!required_dep("x.xsec", "[00]"));
        assert!(!required_dep("sasule\\x.bin", "Sasule\\Clutter\\Scenery\\Beton\\[00]beton1sl"));
        assert!(!required_dep("loko.bin", "Brzdic DAKO BP ([/])"));
        // geometrie z blueprintu ano
        assert!(required_dep("obj.bin", "Juraj\\Tunely\\portal\\portal.igs"));
    }

    #[test]
    fn terrain_texture_tiles() {
        assert!(is_terrain_texture("BaseTextureName") && is_terrain_texture("BaseWinterTextureName"));
        assert!(!is_terrain_texture("TextureID") && !is_terrain_texture("BaseName"));
        let t: Vec<String> = terrain_tiles("A\\B\\Trava.ace").collect();
        assert_eq!((t.len(), t[0].as_str(), t[7].as_str()), (8, "A\\B\\Trava_a", "A\\B\\Trava_h"));
        assert_eq!(terrain_tiles("A\\B\\Trava").next().unwrap(), "A\\B\\Trava_a");
    }

    /// Odkazy bez přípony (jako v `.bin`): díly textury země se zkopírují a chybějící
    /// model, průřez nebo textura země se nahlásí.
    #[test]
    fn terrain_and_missing_files() {
        let rw = std::env::temp_dir().join(format!("exportrw_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&rw);
        let d = rw.join("Assets").join("TestTvurce").join("Zem");
        fs::create_dir_all(d.join("Grass")).unwrap();
        let bp = |name: &str, fields: &[(&str, &str)]| {
            let body: String = fields.iter().map(|(f, v)| format!("<{f}>TestTvurce\\Zem\\{v}</{f}>")).collect();
            fs::write(d.join(name), format!("<cBlueprintLoader><Blueprint>{body}</Blueprint></cBlueprintLoader>")).unwrap();
        };
        for f in ["Trava.TgPcDx", "Trava_A.TgPcDx", "Trava_H.TgPcDx", "Jen_A.TgPcDx", "Jina.TgPcDx"] {
            fs::write(d.join("Grass").join(f), b"x").unwrap();
        }
        fs::write(d.join("model.GeoPcDx"), b"x").unwrap();
        bp("teren.xml", &[("BaseTextureName", "Grass\\Trava"), ("BaseWinterTextureName", "Grass\\Jen")]);
        bp("teren_vadny.xml", &[("BaseTextureName", "Grass\\Neni")]);
        bp("dobry.xml", &[("GeometryID", "model"), ("CollisionGeometryID", "neni")]);
        // vedle leží bez_modelu.xml – stejné jméno, ale model to není
        bp("bez_modelu.xml", &[("GeometryID", "bez_modelu")]);
        bp("bez_prurezu.xml", &[("CrossSectionID", "neni")]);
        // .bin je v pořádku, vedlejší zdrojový .xml má starý odkaz – nic se nehlásí
        bp("dvojice.bin", &[("GeometryID", "dvojice")]);
        bp("dvojice.xml", &[("GeometryID", "stary")]);
        fs::write(d.join("dvojice.GeoPcDx"), b"x").unwrap();
        // mezera před příponou modelu (volně i v archivu)
        bp("s_mezerou.xml", &[("GeometryID", "mezera ")]);
        fs::write(d.join("mezera .GeoPcDx"), b"x").unwrap();
        bp("v_archivu_mezera.xml", &[("GeometryID", "zabaleny2 ")]);
        // model v archivu .ap nechybí
        bp("v_archivu.xml", &[("GeometryID", "zabaleny")]);
        {
            let mut z = zip::ZipWriter::new(File::create(d.join("data.ap")).unwrap());
            for f in ["zabaleny.GeoPcDx", "zabaleny2 .GeoPcDx"] {
                z.start_file(f, zip::write::SimpleFileOptions::default()).unwrap();
            }
            z.finish().unwrap();
        }
        let mut refs = RefSet::default();
        for b in ["teren", "teren_vadny", "dobry", "bez_modelu", "bez_prurezu", "v_archivu", "dvojice", "s_mezerou", "v_archivu_mezera"] {
            refs.add("TestTvurce", "Zem", Some(&format!("{b}.xml")));
        }
        let route = RouteInfo { guid: String::new(), dir: PathBuf::new(), name: "Test".into(), official: true };
        let a = resolve_refs(
            &rw,
            route,
            Scope::Route { include_scenarios: false },
            refs,
            0,
            Vec::new(),
            &dlc::Settings::default().rules(),
            &Whitelist::default(),
            &|_, _| {},
            None,
        )
        .unwrap();
        let p = &a.products[0];
        let needed: Vec<String> = p.needed.keys().map(|s| s.to_lowercase()).collect();
        for f in [
            "grass\\trava.tgpcdx",
            "grass\\trava_a.tgpcdx",
            "grass\\trava_h.tgpcdx",
            "grass\\jen_a.tgpcdx",
            "mezera .geopcdx",
        ] {
            assert!(needed.contains(&f.to_string()), "chybí {f}");
        }
        assert!(!needed.contains(&"grass\\jina.tgpcdx".to_string()));
        let inc: Vec<&str> = p.incomplete.keys().map(|s| s.as_str()).collect();
        assert_eq!(inc, ["bez_modelu.xml", "bez_prurezu.xml", "teren_vadny.xml"]);
        assert!(p.missing.is_empty());
        fs::remove_dir_all(&rw).unwrap();
    }

    #[test]
    fn xsec_is_parsed() {
        assert!(PARSEABLE.contains(&"xsec"));
    }
}