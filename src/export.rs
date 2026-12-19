//! Kopírování povolených složek, zápis README a zabalení do ZIP.

use crate::scan::{walk_files, Analysis, Progress, Scope, Status};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const WARNING: &str = "\
UPOZORNĚNÍ – ZKOPÍROVANÉ OBJEKTY JEN PRO OSOBNÍ POTŘEBU
-------------------------------------------------------
Objekty v tomto archivu jsou jen pro vaši osobní potřebu (např. záloha nebo
přenos mezi vlastními počítači). Zkopírované objekty patří jejich autorům.
Bez jejich svolení je NESMÍTE dále šířit, nahrávat na internet ani prodávat.

Nástroj NIKDY nekopíruje objekty z DLC ani z jiného oficiálního či placeného
obsahu. Takové složky jsou v tomto souboru uvedeny zvlášť, jako nepoužité.";

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub out_dir: PathBuf,
    pub include_route: bool,
    pub delete_folder: bool,
    /// true = jen soubory potřebné pro použité objekty, false = celé složky produktů.
    pub only_needed: bool,
}

#[derive(Clone, Debug)]
pub struct ExportResult {
    pub folder: PathBuf,
    pub zip: PathBuf,
    pub files: u64,
    pub bytes: u64,
    pub folder_deleted: bool,
}

pub fn fmt_size(b: u64) -> String {
    if b == 0 {
        return "0 kB".into();
    }
    let b = b as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else {
        format!("{:.0} kB", (b / 1024.0).max(1.0))
    }
}

/// Čas jako (rok, měsíc, den, hodina, minuta, sekunda) v UTC.
pub fn utc_parts(t: SystemTime) -> (i64, i64, i64, i64, i64, i64) {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    (y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Opak `utc_parts`: datum a čas (UTC) -> SystemTime.
pub fn from_utc_parts(y: i64, m: i64, d: i64, h: i64, mi: i64, s: i64) -> Option<SystemTime> {
    // dny od 1970-01-01 (algoritmus H. Hinnanta)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + s;
    (secs >= 0).then(|| UNIX_EPOCH + std::time::Duration::from_secs(secs as u64))
}

/// Datum souboru pro uživatele: „3. 5. 2025“.
pub fn fmt_date(t: SystemTime) -> String {
    let (y, m, d, ..) = utc_parts(t);
    format!("{d}. {m}. {y}")
}

/// Čas změny souboru do ZIPu (bez něj by měl každý soubor datum 1. 1. 1980).
fn zip_time(t: Option<SystemTime>) -> Option<zip::DateTime> {
    let (y, m, d, h, mi, s) = utc_parts(t?);
    zip::DateTime::from_date_and_time(y as u16, m as u8, d as u8, h as u8, mi as u8, s as u8).ok()
}

pub fn now_string() -> String {
    let (y, m, d, h, mi, _) = utc_parts(SystemTime::now());
    format!("{d}. {m}. {y} {h:02}:{mi:02} UTC")
}

/// Dny od 1970-01-01 -> (rok, měsíc, den) (algoritmus H. Hinnanta).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

pub fn sanitize(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' })
        .collect();
    let t = t.trim().trim_matches('.').trim().replace(' ', "_");
    if t.is_empty() { "trat".into() } else { t.chars().take(60).collect() }
}

pub fn readme(a: &Analysis, o: &ExportOptions, route_copied: bool, files: u64, bytes: u64) -> String {
    let mut s = String::new();
    let mut l = |x: &str| {
        s.push_str(x);
        s.push_str("\r\n");
    };
    l("==========================================================================");
    l(" ExportRW – objekty použité v trati (Train Simulator Classic)");
    l("==========================================================================");
    l("");
    for line in WARNING.lines() {
        l(line);
    }
    l("");
    if a.routes.len() > 1 {
        l(&format!("Tratě ({}), objekty společné více tratím jsou v ZIPu jen jednou:", a.routes.len()));
        for r in &a.routes {
            l(&format!("                 {}   ({})", r.name, r.guid));
        }
    } else {
        l(&format!("Trať:            {}", a.route.name));
        if !a.route.guid.is_empty() {
            l(&format!("GUID trati:      {}", a.route.guid));
        }
    }
    l(&format!("Vytvořeno:       {}", now_string()));
    if let Some(src) = &a.from_list {
        l("Typ exportu:     DOPLNĚNÍ podle seznamu chybějících objektů z jiného PC");
        if src.lists > 1 {
            l(&format!(
                "Seznamy:         {} sloučených seznamů, celkem {} objektů (každý jen jednou)",
                src.lists, src.objects
            ));
        } else {
            l(&format!(
                "Seznam:          {} objektů, vytvořen {} (verze programu {})",
                src.objects, src.created, src.app_version
            ));
        }
        if !src.scope_desc.is_empty() {
            l(&format!("Rozsah na PC 1:  {}", src.scope_desc));
        }
        l("                 Obsahuje jen ty objekty, které tento PC má (a nejsou DLC).");
    } else {
        l(&format!("Rozsah:          {}", a.scope.describe()));
        let what = if a.scope.scenarios_only() { "Soubory scénářů" } else { "Samotná trať" };
        l(&format!(
            "{what}: {}",
            if route_copied {
                "přiloženy (Content\\Routes\\GUID…)"
            } else if o.include_route && a.routes.iter().all(|r| r.official) {
                "NEPŘILOŽENY – trať je oficiální/DLC"
            } else {
                "nepřiloženy"
            }
        ));
    }
    l(&format!(
        "Režim:           {}",
        if o.only_needed { "jen potřebné soubory použitých objektů" } else { "celé složky" }
    ));
    l(&format!("Celkem zkopírováno: {} souborů, {}", files, fmt_size(bytes)));
    l("");
    l("Obsah ZIPu má stejnou strukturu jako složka RailWorks (Assets\\…),");
    l("takže ho lze rozbalit přímo do složky RailWorks.");

    let group = |st: Status| a.products.iter().filter(move |p| p.status() == st);

    l("");
    l("--------------------------------------------------------------------------");
    l(" 1) POUŽITÉ SLOŽKY – zkopírováno");
    l("--------------------------------------------------------------------------");
    let mut any = false;
    for p in group(Status::Copy) {
        any = true;
        let mut notes = Vec::new();
        if !p.direct {
            notes.push("jen jako závislost jiného objektu".to_string());
        }
        if p.has_ap {
            notes.push("obsahuje .ap – uživatel potvrdil, že nejde o DLC".to_string());
        }
        if !p.missing.is_empty() {
            notes.push(format!("{} objektů v ní chybí", p.missing.len()));
        }
        if !p.incomplete.is_empty() {
            notes.push(format!("{} objektům chybí textura nebo model", p.incomplete.len()));
        }
        l(&format!(
            "  {}   ({} souborů, {}, použito objektů: {}){}",
            p.rel(),
            p.export_size(o.only_needed).0,
            fmt_size(p.export_size(o.only_needed).1),
            p.blueprints.len(),
            if notes.is_empty() { String::new() } else { format!("  [{}]", notes.join("; ")) }
        ));
    }
    if !any {
        l("  (žádné)");
    }

    let excluded: Vec<_> = group(Status::Excluded).collect();
    if !excluded.is_empty() {
        l("");
        l("--------------------------------------------------------------------------");
        l(" 1b) VYNECHÁNO na přání uživatele (např. neveřejné objekty) – nezkopírováno");
        l("--------------------------------------------------------------------------");
        for p in excluded {
            l(&format!("  {}   (použito objektů: {})", p.rel(), p.blueprints.len()));
        }
    }

    l("");
    l("--------------------------------------------------------------------------");
    l(" 2) NEPOUŽITÉ – DLC / oficiální nebo placený obsah (nikdy se nekopíruje)");
    l("--------------------------------------------------------------------------");
    any = false;
    for p in group(Status::KnownDlc) {
        any = true;
        l(&format!(
            "  {}   (použito objektů: {}, pravidlo: \"{}\")",
            p.rel(),
            p.blueprints.len(),
            p.known_dlc.as_deref().unwrap_or("")
        ));
    }
    if !any {
        l("  (žádné)");
    }

    l("");
    l("--------------------------------------------------------------------------");
    l(" 3) NEPOUŽITÉ – podezření na DLC (složka obsahuje archiv .ap)");
    l("--------------------------------------------------------------------------");
    any = false;
    for p in group(Status::SuspectedDlc) {
        any = true;
        l(&format!("  {}   (použito objektů: {})", p.rel(), p.blueprints.len()));
    }
    if !any {
        l("  (žádné)");
    } else {
        l("  Archivy .ap používá hlavně oficiální DLC. Pokud jste si jisti, že jde");
        l("  o freeware, můžete to v programu u dané složky potvrdit.");
    }

    l("");
    l("--------------------------------------------------------------------------");
    l(if a.from_list.is_some() {
        " 4) CHYBĚJÍCÍ – jsou na seznamu, ale nemá je ani tento PC"
    } else {
        " 4) CHYBĚJÍCÍ – trať je používá, ale ve vašich Assets nejsou"
    });
    l("--------------------------------------------------------------------------");
    any = false;
    for p in group(Status::NotInstalled) {
        any = true;
        l(&format!("  {}   (použito objektů: {})", p.rel(), p.blueprints.len()));
    }
    if !any {
        l("  (žádné)");
    }

    let unused: Vec<_> = group(Status::Unused).collect();
    if !unused.is_empty() {
        l("");
        l("--------------------------------------------------------------------------");
        l(" 4b) NEPOUŽITÉ – jen zmíněné (např. v seznamu balíčků scénáře),");
        l("     trať z nich nepoužívá žádný objekt, proto se nekopírují");
        l("--------------------------------------------------------------------------");
        for p in unused {
            l(&format!("  {}", p.rel()));
        }
    }

    let partial: Vec<_> = a
        .products
        .iter()
        .filter(|p| p.status() == Status::Copy && !p.missing.is_empty())
        .collect();
    if !partial.is_empty() {
        l("");
        l("--------------------------------------------------------------------------");
        l(" 5) CHYBĚJÍCÍ OBJEKTY uvnitř zkopírovaných složek");
        l("--------------------------------------------------------------------------");
        for p in partial {
            l(&format!("  {}:", p.rel()));
            for m in p.missing.iter().take(30) {
                l(&format!("      {m}"));
            }
            if p.missing.len() > 30 {
                l(&format!("      … a dalších {}", p.missing.len() - 30));
            }
        }
    }

    if !a.parse_errors.is_empty() {
        l("");
        l("--------------------------------------------------------------------------");
        l(&format!(" Nepodařilo se přečíst {} souborů (z nich se nezjistily odkazy):", a.parse_errors.len()));
        l("--------------------------------------------------------------------------");
        for (f, e) in a.parse_errors.iter().take(50) {
            l(&format!("  {f}: {e}"));
        }
    }

    l("");
    l("--------------------------------------------------------------------------");
    l(" Jak to funguje");
    l("--------------------------------------------------------------------------");
    if a.from_list.is_some() {
        l("  Program načetl seznam objektů, které na jiném PC chybí, a dohledal je");
        l(&format!("  v Assets tohoto PC. Prošel {} blueprintů objektů a", a.blueprints_scanned));
    } else {
        l(&format!(
            "  Program přečetl {} souborů trati (dlaždice scenerie, sítě tratí a silnic,",
            a.route_files_scanned
        ));
        l("  terén, nastavení trati a scénáře) a z nich všechny odkazy na objekty");
        l(&format!(
            "  (Poskytovatel\\Produkt\\Blueprint). Pak prošel {} blueprintů objektů a",
            a.blueprints_scanned
        ));
    }
    l("  doplnil i jejich závislosti (zvuky, kabiny, podvozky, …) z jiných složek.");
    if o.only_needed {
        l("  Režim: JEN POTŘEBNÉ SOUBORY. Zkopírovány jsou blueprinty použitých objektů");
        l("  a soubory, na které odkazují (modely .GeoPcDx, textury .TgPcDx, zvuky,");
        l("  skripty, …), plus soubory se stejným názvem. Archivy .ap (u potvrzeného");
        l("  freeware) se kopírují celé. Pokud by nějakému objektu ve hře něco chybělo,");
        l("  použijte režim „celé složky“.");
    } else {
        l("  Režim: CELÉ SLOŽKY. Kopírují se celé složky Assets\\Poskytovatel\\Produkt,");
        l("  ze kterých trať používá aspoň jeden objekt.");
    }
    l("  Složky z DLC se nečtou ani nekopírují.");
    s
}

struct Job {
    src: PathBuf,
    dst: PathBuf,
    size: u64,
}

fn unique(base: &Path, name: &str, ext: &str) -> PathBuf {
    let mut n = 1;
    loop {
        let candidate = if n == 1 { format!("{name}{ext}") } else { format!("{name}_{n}{ext}") };
        let p = base.join(candidate);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

pub fn export(a: &Analysis, o: &ExportOptions, progress: Progress) -> Result<ExportResult, String> {
    let routes_to_copy = o.include_route && a.from_list.is_none() && a.routes.iter().any(|r| !r.official);
    if !routes_to_copy && !a.products.iter().any(|p| p.status() == Status::Copy) {
        return Err("Není co kopírovat – všechny použité objekty jsou DLC, vynechané nebo tady chybí.".into());
    }
    fs::create_dir_all(&o.out_dir).map_err(|e| format!("Nelze vytvořit výstupní složku: {e}"))?;
    let base = format!("{}_{}", sanitize(&a.route.name), if a.from_list.is_some() { "doplneni" } else if a.scope.scenarios_only() { "vozidla" } else { "objekty" });
    let folder = unique(&o.out_dir, &base, "");
    let zip_name = folder.file_name().unwrap().to_string_lossy().to_string();
    let zip_path = unique(&o.out_dir, &zip_name, ".zip");

    // Výstup nesmí ležet uvnitř RailWorks\Assets (kopírovali bychom sami do sebe).
    if let (Ok(out), Ok(assets)) = (o.out_dir.canonicalize(), a.railworks.join("Assets").canonicalize()) {
        if out.starts_with(&assets) {
            return Err("Výstupní složka nesmí být uvnitř RailWorks\\Assets.".into());
        }
    }

    progress("Připravuji seznam souborů…", 0.0);
    let mut jobs: Vec<Job> = Vec::new();
    for p in &a.products {
        // Pojistka: kopíruje se VÝHRADNĚ stav Copy (nikdy DLC / podezření na DLC).
        if p.status() != Status::Copy || p.known_dlc.is_some() {
            continue;
        }
        let dst_dir = folder.join("Assets").join(&p.provider).join(&p.product);
        if let Some(d) = &p.dir {
            if o.only_needed {
                let rels = p.needed.iter().map(|(r, s)| (r.clone(), *s)).chain(p.product_aps.iter().cloned());
                for (rel, size) in rels {
                    jobs.push(Job { src: d.join(&rel), dst: dst_dir.join(&rel), size });
                }
            } else {
                let mut files = Vec::new();
                walk_files(d, &mut files);
                for f in files {
                    let rel = f.strip_prefix(d).unwrap().to_path_buf();
                    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
                    jobs.push(Job { dst: dst_dir.join(rel), src: f, size });
                }
            }
        }
        for ap in &p.provider_aps {
            let dst = folder.join("Assets").join(&p.provider).join(ap.file_name().unwrap());
            if !jobs.iter().any(|j| j.dst == dst) {
                let size = ap.metadata().map(|m| m.len()).unwrap_or(0);
                jobs.push(Job { src: ap.clone(), dst, size });
            }
        }
    }
    // Tratě, nebo jen složky scénářů / jednoho scénáře (nikdy oficiální/DLC tratě ani u seznamu).
    let to_copy: Vec<_> = if o.include_route && a.from_list.is_none() {
        a.routes.iter().filter(|r| !r.official).collect()
    } else {
        Vec::new()
    };
    let route_copied = !to_copy.is_empty();
    for r in to_copy {
        let (src_dir, dst_dir) = {
            let dst = folder.join("Content").join("Routes").join(&r.guid);
            match &a.scope {
                Scope::Route { .. } => (r.dir.clone(), dst),
                Scope::Scenarios { only: None } => (r.dir.join("Scenarios"), dst.join("Scenarios")),
                Scope::Scenarios { only: Some((g, _)) } => {
                    (r.dir.join("Scenarios").join(g), dst.join("Scenarios").join(g))
                }
            }
        };
        let mut files = Vec::new();
        walk_files(&src_dir, &mut files);
        for f in files {
            let rel = f.strip_prefix(&src_dir).unwrap().to_path_buf();
            let size = f.metadata().map(|m| m.len()).unwrap_or(0);
            jobs.push(Job { dst: dst_dir.join(rel), src: f, size });
        }
    }

    // Cesty v ZIPu; stejný cíl (i jen jinými velkými písmeny) se bere jednou.
    let mut jobs: Vec<(String, Job)> = jobs
        .into_iter()
        .map(|j| (j.dst.strip_prefix(&folder).unwrap().to_string_lossy().replace('\\', "/"), j))
        .collect();
    jobs.sort_by_cached_key(|(rel, _)| rel.to_lowercase());
    jobs.dedup_by(|x, y| x.0.eq_ignore_ascii_case(&y.0));

    let files = jobs.len() as u64;
    let bytes_total: u64 = jobs.iter().map(|(_, j)| j.size).sum();
    let keep_folder = !o.delete_folder;
    let text = readme(a, o, route_copied, files, bytes_total);
    let readme_name = format!("README_{}.txt", sanitize(&a.route.name));
    let mut readme_bytes = vec![0xEF, 0xBB, 0xBF];
    readme_bytes.extend_from_slice(text.as_bytes());
    let info = info_json(a);
    if keep_folder {
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        fs::write(folder.join(&readme_name), &readme_bytes).map_err(|e| format!("Zápis README selhal: {e}"))?;
        fs::write(folder.join(INFO_FILE), &info).map_err(|e| format!("Zápis {INFO_FILE} selhal: {e}"))?;
    }

    let head: [(&str, &[u8]); 2] = [(&readme_name, &readme_bytes), (INFO_FILE, &info)];
    let r = pack(&jobs, &zip_path, keep_folder, &head, bytes_total, progress);
    if r.is_err() {
        let _ = fs::remove_file(&zip_path);
    }
    r?;
    progress("Hotovo.", 1.0);
    Ok(ExportResult { folder, zip: zip_path, files, bytes: bytes_total, folder_deleted: o.delete_folder })
}

/// Popis ZIPu pro program na druhém PC (podle něj po nahrání zkontroluje správnou trať).
pub const INFO_FILE: &str = "exportrw.json";

fn info_json(a: &Analysis) -> Vec<u8> {
    let routes: Vec<&crate::scan::RouteInfo> = if !a.routes.is_empty() {
        a.routes.iter().collect()
    } else if !a.route.guid.is_empty() {
        vec![&a.route]
    } else {
        Vec::new()
    };
    let v = serde_json::json!({
        "format": "exportrw-zip",
        "app_version": env!("CARGO_PKG_VERSION"),
        "created": now_string(),
        "routes": routes.iter().map(|r| serde_json::json!({ "guid": r.guid, "name": r.name })).collect::<Vec<_>>(),
    });
    serde_json::to_vec_pretty(&v).unwrap_or_default()
}

/// Soubory, které už komprimované jsou – do ZIPu se jen uloží (další komprese by jen zdržela).
fn already_compressed(rel: &str) -> bool {
    let ext = rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "ap" | "zip" | "7z" | "rar" | "png" | "jpg" | "jpeg" | "ogg" | "mp3")
}

fn zip_opts(rel: &str, size: u64, mtime: Option<SystemTime>) -> zip::write::SimpleFileOptions {
    let mut o = zip::write::SimpleFileOptions::default().large_file(size >= 0xFFFF_FFFF);
    if let Some(t) = zip_time(mtime) {
        o = o.last_modified_time(t);
    }
    if already_compressed(rel) {
        o.compression_method(zip::CompressionMethod::Stored)
    } else {
        o.compression_method(zip::CompressionMethod::Deflated).compression_level(Some(1))
    }
}

/// Větší soubory se nenačítají do paměti, ale balí se postupně přímo z disku.
const IN_MEMORY_MAX: u64 = 64 << 20;
/// Kolik souborů smí vlákna zpracovat dopředu, než se zapíšou do ZIPu (omezuje paměť).
const AHEAD: usize = 256;

/// Přečte soubor jednou: případně ho zkopíruje do složky a zkomprimuje do malého ZIPu v paměti.
/// U velkých souborů jen zkopíruje (balí je pak hlavní vlákno) a vrátí None.
fn prepare(rel: &str, j: &Job, keep_folder: bool) -> Result<Option<Vec<u8>>, String> {
    if keep_folder {
        if let Some(parent) = j.dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }
    if j.size > IN_MEMORY_MAX {
        if keep_folder {
            fs::copy(&j.src, &j.dst).map_err(|e| format!("Kopírování {} selhalo: {e}", j.src.display()))?;
        }
        return Ok(None);
    }
    let data = fs::read(&j.src).map_err(|e| format!("Čtení {} selhalo: {e}", j.src.display()))?;
    if keep_folder {
        fs::write(&j.dst, &data).map_err(|e| format!("Zápis {} selhal: {e}", j.dst.display()))?;
    }
    let mtime = fs::metadata(&j.src).and_then(|m| m.modified()).ok();
    let mut w = zip::ZipWriter::new(io::Cursor::new(Vec::with_capacity(data.len() / 2 + 256)));
    w.start_file(rel, zip_opts(rel, data.len() as u64, mtime)).map_err(|e| format!("ZIP: {e}"))?;
    w.write_all(&data).map_err(|e| format!("ZIP: {e}"))?;
    Ok(Some(w.finish().map_err(|e| format!("ZIP: {e}"))?.into_inner()))
}

/// Kopírování a balení najednou: vlákna čtou a komprimují, hlavní vlákno zapisuje ZIP
/// ve stálém pořadí (seřazeno podle cesty).
fn pack(
    jobs: &[(String, Job)],
    zip_path: &Path,
    keep_folder: bool,
    // soubory na začátek ZIPu (README, exportrw.json)
    head: &[(&str, &[u8])],
    bytes_total: u64,
    progress: Progress,
) -> Result<(), String> {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;

    let zf = File::create(zip_path).map_err(|e| format!("Nelze vytvořit ZIP: {e}"))?;
    let mut zw = zip::ZipWriter::new(BufWriter::with_capacity(1 << 20, zf));
    for (name, data) in head {
        zw.start_file(*name, zip_opts(name, data.len() as u64, Some(SystemTime::now()))).map_err(|e| format!("ZIP: {e}"))?;
        zw.write_all(data).map_err(|e| format!("ZIP: {e}"))?;
    }

    let n = jobs.len();
    let threads = crate::scan::io_threads().min(n.max(1));
    let next = AtomicUsize::new(0);
    let written = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let total = bytes_total.max(1);

    std::thread::scope(|sc| -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel::<(usize, Result<Option<Vec<u8>>, String>)>(threads * 4);
        for _ in 0..threads {
            let tx = tx.clone();
            let (next, written, stop) = (&next, &written, &stop);
            sc.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                while i > written.load(Ordering::Acquire) + AHEAD {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let (rel, j) = &jobs[i];
                if tx.send((i, prepare(rel, j, keep_folder))).is_err() {
                    return;
                }
            });
        }
        drop(tx);

        let result = (|| -> Result<(), String> {
            let mut pending: BTreeMap<usize, Result<Option<Vec<u8>>, String>> = BTreeMap::new();
            let mut done_bytes = 0u64;
            for i in 0..n {
                let r = loop {
                    if let Some(r) = pending.remove(&i) {
                        break r;
                    }
                    let (k, r) = rx.recv().map_err(|_| "ZIP: zpracování souborů se nečekaně přerušilo".to_string())?;
                    pending.insert(k, r);
                };
                let (rel, j) = &jobs[i];
                match r? {
                    Some(mini) => {
                        let mut ar = zip::ZipArchive::new(io::Cursor::new(mini)).map_err(|e| format!("ZIP: {e}"))?;
                        let f = ar.by_index_raw(0).map_err(|e| format!("ZIP: {e}"))?;
                        zw.raw_copy_file(f).map_err(|e| format!("ZIP: {e}"))?;
                    }
                    None => {
                        let mtime = fs::metadata(&j.src).and_then(|m| m.modified()).ok();
                        zw.start_file(rel.as_str(), zip_opts(rel, j.size, mtime)).map_err(|e| format!("ZIP: {e}"))?;
                        let mut src = File::open(&j.src).map_err(|e| format!("{}: {e}", j.src.display()))?;
                        io::copy(&mut src, &mut zw).map_err(|e| format!("ZIP: {e}"))?;
                    }
                }
                written.store(i + 1, Ordering::Release);
                done_bytes += j.size;
                if i % 25 == 0 || i + 1 == n {
                    progress(
                        &format!("Kopíruji a balím do ZIP: {} / {n} souborů ({})", i + 1, fmt_size(done_bytes)),
                        done_bytes as f32 / total as f32,
                    );
                }
            }
            Ok(())
        })();
        if result.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        // rx se zahodí na konci bloku -> čekající vlákna skončí
        drop(rx);
        result
    })?;

    let mut inner = zw.finish().map_err(|e| format!("ZIP: {e}"))?;
    inner.flush().map_err(|e| format!("ZIP: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn run(keep_folder: bool) {
        let root = std::env::temp_dir().join(format!("ts pack test {keep_folder} {}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (src, out) = (root.join("src"), root.join("out"));
        fs::create_dir_all(src.join("sub")).unwrap();
        // text (komprimuje se), .ap (jen uloží), velký soubor (balí se přímo z disku)
        let text: Vec<u8> = b"railworks blueprint ".repeat(5000);
        let ap: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let big: Vec<u8> = (0..(IN_MEMORY_MAX as usize + 1000)).map(|i| (i % 251) as u8).collect();
        let files: Vec<(&str, &Vec<u8>)> = vec![("a.xml", &text), ("sub/b.ap", &ap), ("sub/velky.bin", &big)];
        let mut jobs = Vec::new();
        for (rel, data) in &files {
            fs::write(src.join(rel), data).unwrap();
            jobs.push((
                rel.to_string(),
                Job { src: src.join(rel), dst: out.join(rel), size: data.len() as u64 },
            ));
        }
        let zip_path = root.join("test.zip");
        let total = files.iter().map(|(_, d)| d.len() as u64).sum();
        pack(&jobs, &zip_path, keep_folder, &[("README.txt", b"readme")], total, &|_, _| {}).unwrap();

        let mut ar = zip::ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        assert_eq!(ar.len(), 4);
        assert_eq!(ar.by_index(0).unwrap().name(), "README.txt");
        for (rel, data) in &files {
            let mut f = ar.by_name(rel).unwrap();
            let expect =
                if rel.ends_with(".ap") { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            assert_eq!(f.compression(), expect, "{rel}");
            let mut got = Vec::new();
            f.read_to_end(&mut got).unwrap();
            assert!(got == **data, "obsah {rel}");
            assert!(f.last_modified().is_some_and(|t| t.year() > 1980), "datum {rel}");
            assert_eq!(out.join(rel).exists(), keep_folder, "kopie {rel}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dates_round_trip() {
        let t = from_utc_parts(2025, 3, 1, 13, 45, 7).unwrap();
        assert_eq!(utc_parts(t), (2025, 3, 1, 13, 45, 7));
        assert_eq!(fmt_date(t), "1. 3. 2025");
        let t = from_utc_parts(2024, 2, 29, 0, 0, 0).unwrap();
        assert_eq!(utc_parts(t), (2024, 2, 29, 0, 0, 0));
    }

    #[test]
    fn pack_with_folder() {
        run(true);
    }

    #[test]
    fn pack_without_folder() {
        run(false);
    }
}
