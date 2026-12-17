//! Kopírování povolených složek, zápis README a zabalení do ZIP.

use crate::scan::{walk_files, Analysis, Progress, Scope, Status};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const WARNING: &str = "\
UPOZORNĚNÍ – POUZE PRO OSOBNÍ POUŽITÍ
-------------------------------------
Tento nástroj slouží jen k osobní potřebě (např. záloha nebo přenos objektů
mezi vlastními počítači). Zkopírované objekty patří jejich autorům.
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

pub fn now_string() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // převod dní od 1970-01-01 na datum (algoritmus H. Hinnanta)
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
    format!("{d}. {m}. {y} {:02}:{:02} UTC", rem / 3600, (rem % 3600) / 60)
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
    l(" TS Classic – export objektů použitých v trati");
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

    let total: u64 = jobs.iter().map(|j| j.size).sum::<u64>().max(1);
    let mut copied = 0u64;
    let mut files = 0u64;
    let mut last = 0u64;
    for j in &jobs {
        if let Some(parent) = j.dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::copy(&j.src, &j.dst).map_err(|e| format!("Kopírování {} selhalo: {e}", j.src.display()))?;
        copied += j.size;
        files += 1;
        if files - last >= 25 {
            last = files;
            progress(
                &format!("Kopíruji: {files} / {} souborů ({})", jobs.len(), fmt_size(copied)),
                copied as f32 / total as f32 * 0.5,
            );
        }
    }

    let text = readme(a, o, route_copied, files, copied);
    let readme_path = folder.join(format!("README_{}.txt", sanitize(&a.route.name)));
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    fs::write(&readme_path, bytes).map_err(|e| format!("Zápis README selhal: {e}"))?;

    // ZIP
    let mut all = Vec::new();
    walk_files(&folder, &mut all);
    all.sort();
    let zip_total: u64 = all.iter().map(|f| f.metadata().map(|m| m.len()).unwrap_or(0)).sum::<u64>().max(1);
    let zf = File::create(&zip_path).map_err(|e| format!("Nelze vytvořit ZIP: {e}"))?;
    let mut zw = zip::ZipWriter::new(BufWriter::new(zf));
    let mut done = 0u64;
    for (i, f) in all.iter().enumerate() {
        let rel = f.strip_prefix(&folder).unwrap().to_string_lossy().replace('\\', "/");
        let size = f.metadata().map(|m| m.len()).unwrap_or(0);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1))
            .large_file(size >= 0xFFFF_FFFF);
        zw.start_file(rel, opts).map_err(|e| format!("ZIP: {e}"))?;
        let mut src = File::open(f).map_err(|e| format!("{}: {e}", f.display()))?;
        io::copy(&mut src, &mut zw).map_err(|e| format!("ZIP: {e}"))?;
        done += size;
        if i % 25 == 0 {
            progress(
                &format!("Balím do ZIP: {} / {} souborů", i + 1, all.len()),
                0.5 + done as f32 / zip_total as f32 * 0.5,
            );
        }
    }
    let mut inner = zw.finish().map_err(|e| format!("ZIP: {e}"))?;
    inner.flush().map_err(|e| format!("ZIP: {e}"))?;
    drop(inner);

    let mut folder_deleted = false;
    if o.delete_folder {
        folder_deleted = fs::remove_dir_all(&folder).is_ok();
    }
    progress("Hotovo.", 1.0);
    Ok(ExportResult { folder, zip: zip_path, files, bytes: copied, folder_deleted })
}
