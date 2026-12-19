//! Nahrání ZIPu (od kamaráda) do RailWorks.
//!
//! Nejdřív se každý soubor porovná s tím, co už je na disku: nový / stejný / jiná verze.
//! Nové se nahrají, stejné přeskočí a jiné verze se NIKDY nepřepíšou samy – jen ty,
//! které uživatel zaškrtne. Přepsané soubory se zálohují a celé nahrání jde vrátit.
//! DLC a oficiální tratě se nenahrávají vůbec.

use crate::dlc::{self, Rules};
use crate::export::{from_utc_parts, INFO_FILE};
use crate::scan::Progress;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Na disku ještě není.
    New,
    /// Na disku je a je stejný – přeskočí se.
    Same,
    /// Na disku je jiná verze – přepíše se jen na přání uživatele.
    Different,
}

#[derive(Clone, Debug)]
pub struct Entry {
    /// Index ZIPu v `Plan::zips` a položky v něm.
    pub zip: usize,
    pub index: usize,
    /// Cesta od složky RailWorks (s „\“), např. `Assets\Tvurce\Slozka\x.bin`.
    pub rel: String,
    pub size: u64,
    pub zip_time: Option<SystemTime>,
    pub kind: Kind,
    pub local_size: u64,
    pub local_time: Option<SystemTime>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub railworks: PathBuf,
    pub zips: Vec<PathBuf>,
    pub entries: Vec<Entry>,
    /// Složky, které se nenahrají, protože jsou DLC nebo oficiální trať -> počet souborů.
    pub skipped_dlc: BTreeMap<String, usize>,
    /// Ostatní soubory v ZIPu (README apod.) – nenahrávají se.
    pub other: usize,
    /// Tratě, pro které ZIP je (z exportrw.json): (GUID, název).
    pub routes: Vec<(String, String)>,
}

impl Plan {
    pub fn count(&self, k: Kind) -> usize {
        self.entries.iter().filter(|e| e.kind == k).count()
    }
    pub fn bytes(&self, k: Kind) -> u64 {
        self.entries.iter().filter(|e| e.kind == k).map(|e| e.size).sum()
    }
}

#[derive(Clone, Debug)]
pub struct Done {
    pub added: usize,
    pub replaced: usize,
    pub bytes: u64,
    /// Složka se zálohou (a záznamem pro vrácení), pokud se něco zapsalo.
    pub backup: Option<PathBuf>,
    pub routes: Vec<(String, String)>,
    /// Nahrála se i nějaká trať (Content\Routes) – je potřeba znovu načíst seznam tratí.
    pub routes_added: bool,
}

/// Cesta v ZIPu -> cesta od RailWorks. Bere jen `Assets\…` a `Content\Routes\…` (i když jsou
/// v ZIPu ještě v nějaké složce navíc). Cesty s „..“ nebo absolutní odmítne zip sám.
fn rail_rel(name: &Path) -> Option<Vec<String>> {
    let comps: Vec<String> = name
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    let start = comps.iter().position(|c| c.eq_ignore_ascii_case("Assets") || c.eq_ignore_ascii_case("Content"))?;
    let r = comps[start..].to_vec();
    if r[0].eq_ignore_ascii_case("Assets") {
        (r.len() >= 3).then_some(r)
    } else {
        (r.len() >= 4 && r[1].eq_ignore_ascii_case("Routes")).then_some(r)
    }
}

/// Je cesta DLC nebo oficiální trať? Vrátí složku, pod kterou se to vypíše.
fn blocked(r: &[String], rules: &Rules) -> Option<String> {
    if r[0].eq_ignore_ascii_case("Assets") {
        if r.len() >= 4 {
            rules.matches(&r[1], &r[2]).map(|_| format!("Assets\\{}\\{}", r[1], r[2]))
        } else {
            // archiv přímo ve složce tvůrce – může obsahovat cokoli od tohoto tvůrce
            rules.touches_provider(&r[1]).then(|| format!("Assets\\{}", r[1]))
        }
    } else {
        dlc::is_official_route_guid(&r[2]).then(|| format!("Content\\Routes\\{}", r[2]))
    }
}

fn zip_entry_time(t: Option<zip::DateTime>) -> Option<SystemTime> {
    let t = t?;
    if t.year() <= 1980 {
        // výchozí datum ZIPu (starší exporty) – skutečné datum neznáme
        return None;
    }
    from_utc_parts(t.year() as i64, t.month() as i64, t.day() as i64, t.hour() as i64, t.minute() as i64, t.second() as i64)
}

fn same_content(a: &mut impl Read, b: &mut impl Read) -> io::Result<bool> {
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = read_full(a, &mut x)?;
        let m = read_full(b, &mut y)?;
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Projde ZIPy a porovná jejich obsah se soubory v RailWorks. Nic nezapisuje.
pub fn plan(rw: &Path, zips: &[PathBuf], rules: &Rules, progress: Progress) -> Result<Plan, String> {
    let mut plan = Plan { railworks: rw.to_path_buf(), zips: zips.to_vec(), ..Default::default() };
    let mut seen: HashSet<String> = HashSet::new();
    let mut archives = Vec::new();
    for (zi, zp) in zips.iter().enumerate() {
        let name = zp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut z = File::open(zp)
            .map_err(|e| e.to_string())
            .and_then(|f| zip::ZipArchive::new(f).map_err(|e| e.to_string()))
            .map_err(|e| format!("{name}: {e}"))?;
        progress(&trf!("Čtu {name}…", "Reading {name}…"), 0.0);
        for i in 0..z.len() {
            let f = z.by_index_raw(i).map_err(|e| format!("{name}: {e}"))?;
            if f.is_dir() {
                continue;
            }
            let Some(path) = f.enclosed_name() else {
                plan.other += 1;
                continue;
            };
            if path.file_name().is_some_and(|n| n == INFO_FILE) {
                drop(f);
                let mut s = String::new();
                if z.by_index(i).ok().and_then(|mut f| f.read_to_string(&mut s).ok()).is_some() {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                        for r in v["routes"].as_array().into_iter().flatten() {
                            let g = r["guid"].as_str().unwrap_or_default().to_string();
                            let n = r["name"].as_str().unwrap_or_default().to_string();
                            if !g.is_empty() && !plan.routes.iter().any(|(x, _)| x.eq_ignore_ascii_case(&g)) {
                                plan.routes.push((g, n));
                            }
                        }
                    }
                }
                continue;
            }
            let Some(r) = rail_rel(&path) else {
                plan.other += 1;
                continue;
            };
            if let Some(folder) = blocked(&r, rules) {
                *plan.skipped_dlc.entry(folder).or_default() += 1;
                continue;
            }
            let rel = r.join("\\");
            if !seen.insert(rel.to_lowercase()) {
                continue; // stejný soubor už je v jiném ZIPu
            }
            plan.entries.push(Entry {
                zip: zi,
                index: i,
                rel,
                size: f.size(),
                zip_time: zip_entry_time(f.last_modified()),
                kind: Kind::New,
                local_size: 0,
                local_time: None,
            });
        }
        archives.push(z);
    }

    // porovnání s diskem: jiná velikost = jiná verze, stejná velikost = porovná se obsah
    let total: u64 = plan.entries.iter().map(|e| e.size).sum::<u64>().max(1);
    let mut done = 0u64;
    let n = plan.entries.len();
    for (i, e) in plan.entries.iter_mut().enumerate() {
        if i % 50 == 0 {
            progress(&trf!("Porovnávám se soubory v RailWorks: {i} / {n}", "Comparing with the files in RailWorks: {i} / {n}"), done as f32 / total as f32);
        }
        done += e.size;
        let local = rw.join(&e.rel);
        let Ok(meta) = fs::metadata(&local) else { continue };
        if !meta.is_file() {
            e.kind = Kind::Different;
            continue;
        }
        e.local_size = meta.len();
        e.local_time = meta.modified().ok();
        e.kind = if meta.len() != e.size {
            Kind::Different
        } else {
            let mut zf = archives[e.zip].by_index(e.index).map_err(|err| format!("{}: {err}", e.rel))?;
            let mut lf = BufReader::new(File::open(&local).map_err(|err| format!("{}: {err}", local.display()))?);
            if same_content(&mut zf, &mut lf).map_err(|err| format!("{}: {err}", e.rel))? {
                Kind::Same
            } else {
                Kind::Different
            }
        };
    }
    progress(tr!("Porovnání dokončeno.", "Comparison finished."), 1.0);
    Ok(plan)
}

const MANIFEST: &str = "nahrani.txt";
const MANIFEST_HEAD: &str = "ExportRW-nahrani 1";
const UNDONE: &str = "vraceno.txt";

pub fn backups_dir() -> PathBuf {
    dlc::config_dir().join("zalohy")
}

fn stamp() -> String {
    let (y, m, d, h, mi, s) = crate::export::utc_parts(SystemTime::now());
    format!("{y}-{m:02}-{d:02}_{h:02}-{mi:02}-{s:02}")
}

/// Nahraje nové soubory a ty jiné verze, které jsou v `overwrite` (indexy do `plan.entries`).
pub fn apply(plan: &Plan, overwrite: &HashSet<usize>, progress: Progress) -> Result<Done, String> {
    let rw = &plan.railworks;
    let todo: Vec<(usize, &Entry)> = plan
        .entries
        .iter()
        .enumerate()
        .filter(|(i, e)| e.kind == Kind::New || (e.kind == Kind::Different && overwrite.contains(i)))
        .collect();
    let mut done = Done { added: 0, replaced: 0, bytes: 0, backup: None, routes: plan.routes.clone(), routes_added: false };
    if todo.is_empty() {
        return Ok(done);
    }
    let mut archives = Vec::new();
    for zp in &plan.zips {
        archives.push(
            File::open(zp)
                .map_err(|e| e.to_string())
                .and_then(|f| zip::ZipArchive::new(f).map_err(|e| e.to_string()))
                .map_err(|e| format!("{}: {e}", zp.display()))?,
        );
    }
    // záznam pro vrácení – zapisuje se průběžně, takže jde vrátit i přerušené nahrání
    let mut bdir = backups_dir().join(stamp());
    let mut k = 1;
    while bdir.exists() {
        k += 1;
        bdir = backups_dir().join(format!("{}_{k}", stamp()));
    }
    fs::create_dir_all(&bdir).map_err(|e| trf!("Nelze vytvořit zálohu {}: {e}", "Can't create the backup {}: {e}", bdir.display()))?;
    let mut man = File::create(bdir.join(MANIFEST)).map_err(|e| trf!("Záloha: {e}", "Backup: {e}"))?;
    writeln!(man, "{MANIFEST_HEAD}\nRW\t{}", rw.display()).map_err(|e| trf!("Záloha: {e}", "Backup: {e}"))?;
    done.backup = Some(bdir.clone());

    let total: u64 = todo.iter().map(|(_, e)| e.size).sum::<u64>().max(1);
    let n = todo.len();
    for (i, (_, e)) in todo.iter().enumerate() {
        if i % 25 == 0 {
            progress(&trf!("Nahrávám do RailWorks: {i} / {n}", "Installing into RailWorks: {i} / {n}"), done.bytes as f32 / total as f32);
        }
        let target = rw.join(&e.rel);
        let replace = e.kind == Kind::Different;
        if replace {
            let b = bdir.join(&e.rel);
            if let Some(p) = b.parent() {
                fs::create_dir_all(p).map_err(|err| trf!("Záloha: {err}", "Backup: {err}"))?;
            }
            fs::copy(&target, &b).map_err(|err| trf!("Záloha {}: {err}", "Backup {}: {err}", target.display()))?;
            writeln!(man, "R\t{}", e.rel).map_err(|err| trf!("Záloha: {err}", "Backup: {err}"))?;
        } else {
            writeln!(man, "N\t{}", e.rel).map_err(|err| trf!("Záloha: {err}", "Backup: {err}"))?;
        }
        man.flush().ok();
        if let Some(p) = target.parent() {
            fs::create_dir_all(p).map_err(|err| format!("{}: {err}", p.display()))?;
        }
        let mut zf = archives[e.zip].by_index(e.index).map_err(|err| format!("{}: {err}", e.rel))?;
        let mut out = File::create(&target).map_err(|err| format!("{}: {err}", target.display()))?;
        io::copy(&mut zf, &mut out).map_err(|err| format!("{}: {err}", target.display()))?;
        if let Some(t) = e.zip_time {
            let _ = out.set_modified(t);
        }
        if replace {
            done.replaced += 1;
        } else {
            done.added += 1;
        }
        if e.rel.to_lowercase().starts_with("content\\") {
            done.routes_added = true;
        }
        done.bytes += e.size;
    }
    progress(tr!("Nahráno.", "Installed."), 1.0);
    Ok(done)
}

/// Poslední nahrání, které ještě nebylo vráceno: (složka zálohy, popis).
pub fn last_import() -> Option<(PathBuf, String)> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(backups_dir())
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST).is_file() && !p.join(UNDONE).exists())
        .collect();
    dirs.sort();
    let d = dirs.pop()?;
    let lines = read_manifest(&d).ok()?.1;
    let (n, r) = lines.iter().fold((0, 0), |(n, r), (k, _)| if *k == 'N' { (n + 1, r) } else { (n, r + 1) });
    let name = d.file_name()?.to_string_lossy().to_string();
    Some((d, trf!("{name}: {n} nových, {r} přepsaných souborů", "{name}: {n} new, {r} replaced files")))
}

#[allow(clippy::type_complexity)]
fn read_manifest(dir: &Path) -> Result<(PathBuf, Vec<(char, String)>), String> {
    let f = File::open(dir.join(MANIFEST)).map_err(|e| trf!("Záznam nahrání: {e}", "Install record: {e}"))?;
    let mut rw = None;
    let mut lines = Vec::new();
    for (i, l) in BufReader::new(f).lines().enumerate() {
        let l = l.map_err(|e| e.to_string())?;
        if i == 0 {
            if l.trim() != MANIFEST_HEAD {
                return Err(tr!("Neznámý formát záznamu nahrání.", "Unknown install record format.").into());
            }
            continue;
        }
        let Some((k, v)) = l.split_once('\t') else { continue };
        match k {
            "RW" => rw = Some(PathBuf::from(v)),
            "N" | "R" => {
                // jen cesty, které program sám zapsal – nikdy ven z RailWorks
                if Path::new(v).components().all(|c| matches!(c, Component::Normal(_))) {
                    lines.push((k.chars().next().unwrap(), v.to_string()));
                }
            }
            _ => {}
        }
    }
    Ok((rw.ok_or(tr!("Záznam nahrání nemá složku RailWorks.", "The install record has no RailWorks folder."))?, lines))
}

/// Vrátí nahrání: nové soubory smaže, přepsané obnoví ze zálohy.
pub fn undo(dir: &Path) -> Result<String, String> {
    let (rw, lines) = read_manifest(dir)?;
    let (mut removed, mut restored, mut failed) = (0, 0, 0);
    for (k, rel) in lines.iter().rev() {
        let target = rw.join(rel);
        let ok = if *k == 'N' {
            let r = fs::remove_file(&target).is_ok() || !target.exists();
            // prázdné složky, které nahrání vytvořilo
            let mut p = target.parent();
            while let Some(d) = p {
                if d == rw || fs::remove_dir(d).is_err() {
                    break;
                }
                p = d.parent();
            }
            if r {
                removed += 1;
            }
            r
        } else {
            let r = fs::copy(dir.join(rel), &target).is_ok();
            if r {
                restored += 1;
            }
            r
        };
        if !ok {
            failed += 1;
        }
    }
    let _ = fs::write(dir.join(UNDONE), "vráceno\n");
    let mut msg = trf!("Nahrání vráceno: smazáno {removed} nových souborů, obnoveno {restored} přepsaných.", "Install undone: deleted {removed} new files, restored {restored} replaced ones.");
    if failed > 0 {
        msg.push_str(&trf!(" {failed} souborů se nepodařilo vrátit.", " {failed} files could not be restored."));
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn plan_apply_undo() {
        let root = std::env::temp_dir().join(format!("exportrw_import_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let rw = root.join("RailWorks");
        let prod = rw.join("Assets").join("Autor").join("Slozka");
        fs::create_dir_all(&prod).unwrap();
        fs::write(prod.join("stejny.bin"), b"AAAA").unwrap();
        fs::write(prod.join("jiny.bin"), b"moje verze").unwrap();

        let zp = root.join("od_kamarada.zip");
        let mut w = zip::ZipWriter::new(File::create(&zp).unwrap());
        for (name, data) in [
            ("README_x.txt", &b"readme"[..]),
            ("Assets/Autor/Slozka/stejny.bin", b"AAAA"),
            ("Assets/Autor/Slozka/jiny.bin", b"kamaradova"),
            ("Assets/Autor/Slozka/novy/novy.bin", b"nove"),
            ("Assets/Kuju/RailSimulator/x.bin", b"dlc"),
            ("../mimo.bin", b"zle"),
        ] {
            w.start_file(name, SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();

        let rules = dlc::Settings::default().rules();
        let p = plan(&rw, &[zp], &rules, &|_, _| {}).unwrap();
        let kind = |n: &str| p.entries.iter().find(|e| e.rel.ends_with(n)).map(|e| e.kind);
        assert_eq!(kind("stejny.bin"), Some(Kind::Same));
        assert_eq!(kind("jiny.bin"), Some(Kind::Different));
        assert_eq!(kind("novy.bin"), Some(Kind::New));
        assert_eq!(p.entries.len(), 3, "DLC ani cesta ven z RailWorks se nenahrají");
        assert_eq!(p.skipped_dlc.get("Assets\\Kuju\\RailSimulator"), Some(&1));

        // bez zaškrtnutí se jiná verze nepřepíše
        let d = apply(&p, &HashSet::new(), &|_, _| {}).unwrap();
        assert_eq!((d.added, d.replaced), (1, 0));
        assert_eq!(fs::read(prod.join("jiny.bin")).unwrap(), b"moje verze");
        assert_eq!(fs::read(prod.join("novy").join("novy.bin")).unwrap(), b"nove");
        assert!(!rw.join("Assets").join("Kuju").exists());
        undo(d.backup.as_ref().unwrap()).unwrap();
        assert!(!prod.join("novy").exists(), "vrácení smaže nové soubory i prázdné složky");

        // se zaškrtnutím se přepíše, záloha jde vrátit
        let i = p.entries.iter().position(|e| e.rel.ends_with("jiny.bin")).unwrap();
        let d = apply(&p, &HashSet::from([i]), &|_, _| {}).unwrap();
        assert_eq!((d.added, d.replaced), (1, 1));
        assert_eq!(fs::read(prod.join("jiny.bin")).unwrap(), b"kamaradova");
        undo(d.backup.as_ref().unwrap()).unwrap();
        assert_eq!(fs::read(prod.join("jiny.bin")).unwrap(), b"moje verze");
        assert!(prod.join("stejny.bin").exists());

        let _ = fs::remove_dir_all(d.backup.unwrap());
        fs::remove_dir_all(&root).unwrap();
    }
}
