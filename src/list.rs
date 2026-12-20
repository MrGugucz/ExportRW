//! Seznam chybějících objektů – přenos mezi dvěma PC.
//!
//! PC 1 (má trať, chybí mu objekty) uloží seznam `.json`.
//! PC 2 (objekty má) seznam načte a vyexportuje jen ty objekty (bez DLC).

use crate::scan::{Analysis, ListSource, RefSet, Status};
use serde_json::{json, Value};
use std::path::Path;

pub const FORMAT: &str = "ts-objekty-seznam";

#[derive(Clone, Debug)]
pub struct ListItem {
    pub provider: String,
    pub product: String,
    /// Na PC 1 chybí celá složka (jinak jen některé objekty v ní).
    pub folder_missing: bool,
    pub blueprints: Vec<String>,
    /// Z `blueprints` ty, které PC 1 má, ale chybí jim soubor (např. textura).
    /// Do `blueprints` patří taky, takže je vyexportuje i starší verze programu.
    pub incomplete: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MissingList {
    pub route_name: String,
    pub route_guid: String,
    pub created: String,
    pub app_version: String,
    /// Co se na PC 1 analyzovalo (např. "jen scénáře").
    pub scope_desc: String,
    pub items: Vec<ListItem>,
    /// Kolik seznamů bylo sloučeno (1 = jeden seznam).
    pub merged: usize,
}

/// 1 objekt, 2–4 objekty, 5+ objektů
fn objekt_tvar(n: usize) -> &'static str {
    if crate::i18n::en() {
        return if n == 1 { "object" } else { "objects" };
    }
    match n {
        1 => "objekt",
        2..=4 => "objekty",
        _ => "objektů",
    }
}

impl MissingList {
    pub fn objects(&self) -> usize {
        self.items.iter().map(|i| i.blueprints.len()).sum()
    }

    /// Čitelný seznam chybějících objektů (např. do Discordu).
    /// `limit` = max. počet znaků: seznam se postupně zkracuje (méně objektů na složku,
    /// pak jen složky), aby se vešel. Celé je to v bloku ``` – podtržítka v názvech
    /// složek by jinak Discord bral jako formátování.
    pub fn to_text(&self, limit: Option<usize>) -> String {
        for per_folder in [usize::MAX, 10, 3, 0] {
            let t = self.text_with(per_folder, usize::MAX);
            if limit.is_none_or(|l| t.chars().count() <= l) {
                return t;
            }
        }
        // ani samotné složky se nevejdou – ubírat složky od konce
        let limit = limit.unwrap_or(usize::MAX);
        let mut folders = self.items.len();
        loop {
            let t = self.text_with(0, folders);
            if folders == 0 || t.chars().count() <= limit {
                return t;
            }
            folders -= 1;
        }
    }

    fn text_with(&self, per_folder: usize, max_folders: usize) -> String {
        let whole: Vec<&ListItem> = self.items.iter().filter(|i| i.folder_missing).collect();
        let partial: Vec<&ListItem> = self.items.iter().filter(|i| !i.folder_missing).collect();
        let mut s = trf!(
            "Chybějící objekty – {} ({} {} v {} {})\n```\n", "Missing objects – {} ({} {} in {} {})\n```\n",
            self.route_name,
            self.objects(),
            objekt_tvar(self.objects()),
            self.items.len(),
            if self.items.len() == 1 { tr!("složce", "folder") } else { tr!("složkách", "folders") }
        );
        let mut shown = 0usize;
        let mut section = |s: &mut String, title: &str, items: &[&ListItem], whole: bool| {
            if items.is_empty() || shown >= max_folders {
                return;
            }
            s.push_str(title);
            s.push('\n');
            for it in items {
                if shown >= max_folders {
                    break;
                }
                shown += 1;
                let n = it.blueprints.len();
                if whole {
                    s.push_str(&format!("Assets\\{}\\{} ({n} {})\n", it.provider, it.product, objekt_tvar(n)));
                } else {
                    let inc = it.incomplete.len();
                    if inc > 0 {
                        s.push_str(&trf!(
                            "Assets\\{}\\{} – chybí {n} (z toho {inc} {} bez textur nebo modelu)\n", "Assets\\{}\\{} – {n} missing ({inc} of them {} without textures or model)\n",
                            it.provider,
                            it.product,
                            objekt_tvar(inc)
                        ));
                    } else {
                        s.push_str(&trf!("Assets\\{}\\{} – chybí {n}\n", "Assets\\{}\\{} – {n} missing\n", it.provider, it.product));
                    }
                }
                if !whole {
                    for b in it.blueprints.iter().take(per_folder) {
                        s.push_str(&format!("    {b}\n"));
                    }
                    if per_folder > 0 && n > per_folder {
                        s.push_str(&trf!("    … a dalších {}\n", "    … and {} more\n", n - per_folder));
                    }
                }
            }
            s.push('\n');
        };
        section(&mut s, tr!("Celé složky, které chybí:", "Whole folders that are missing:"), &whole, true);
        section(&mut s, tr!("Složky, ve kterých něco chybí:", "Folders with something missing:"), &partial, false);
        if shown < self.items.len() {
            s.push_str(&trf!("… a dalších {} složek\n", "… and {} more folders\n", self.items.len() - shown));
        }
        while s.ends_with("\n\n") {
            s.pop();
        }
        s.push_str("```");
        s
    }

    /// Kolik objektů by šlo do seznamu (bez sestavování celého seznamu).
    pub fn count(a: &Analysis) -> usize {
        a.products
            .iter()
            .map(|p| match p.status() {
                Status::NotInstalled => p.blueprints.len(),
                Status::Copy | Status::Excluded | Status::SuspectedDlc => p.missing.len() + p.incomplete.len(),
                Status::KnownDlc | Status::Unused => 0,
            })
            .sum()
    }

    /// Sestaví seznam z výsledku analýzy: celé chybějící složky + chybějící objekty
    /// v nainstalovaných složkách. DLC se do seznamu nedává (stejně by se nepřeneslo).
    pub fn from_analysis(a: &Analysis) -> MissingList {
        let mut items = Vec::new();
        for p in &a.products {
            let (bps, incomplete): (Vec<String>, Vec<String>) = match p.status() {
                Status::NotInstalled => (p.blueprints.iter().cloned().collect(), Vec::new()),
                Status::Copy | Status::Excluded | Status::SuspectedDlc => {
                    let inc: Vec<String> = p.incomplete.keys().filter(|b| !p.missing.contains(b)).cloned().collect();
                    (p.missing.iter().chain(&inc).cloned().collect(), inc)
                }
                Status::KnownDlc | Status::Unused => (Vec::new(), Vec::new()),
            };
            if bps.is_empty() {
                continue;
            }
            items.push(ListItem {
                provider: p.provider.clone(),
                product: p.product.clone(),
                folder_missing: !p.installed(),
                blueprints: bps,
                incomplete,
            });
        }
        items.sort_by_key(|i| (i.provider.to_lowercase(), i.product.to_lowercase()));
        MissingList {
            route_name: if a.routes.len() > 1 {
                a.routes.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(" + ")
            } else {
                a.route.name.clone()
            },
            route_guid: a.route.guid.clone(),
            created: crate::export::now_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            scope_desc: a.scope.describe(),
            items,
            merged: 1,
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|i| {
                json!({
                    "provider": i.provider,
                    "product": i.product,
                    "folder_missing": i.folder_missing,
                    "blueprints": i.blueprints,
                    "incomplete": i.incomplete,
                })
            })
            .collect();
        let v = json!({
            "format": FORMAT,
            "format_version": 1,
            "app_version": self.app_version,
            "created": self.created,
            "route": { "name": self.route_name, "guid": self.route_guid },
            "scope": self.scope_desc,
            "missing": items,
        });
        let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| trf!("Nelze uložit seznam: {e}", "Can't save the list: {e}"))
    }

    pub fn load(path: &Path) -> Result<MissingList, String> {
        let bytes = std::fs::read(path).map_err(|e| trf!("Nelze načíst seznam: {e}", "Can't load the list: {e}"))?;
        let text = crate::xml::decode_text(&bytes);
        let v: Value = serde_json::from_str(&text).map_err(|_| tr!("Soubor není platný seznam (JSON).", "The file is not a valid list (JSON).").to_string())?;
        if v["format"].as_str() != Some(FORMAT) {
            return Err(tr!("Tohle není seznam z ExportRW.", "This is not a list from ExportRW.").into());
        }
        let s = |x: &Value| x.as_str().unwrap_or("").to_string();
        let mut items = Vec::new();
        for it in v["missing"].as_array().ok_or(tr!("Seznam neobsahuje položky.", "The list has no items."))? {
            let provider = s(&it["provider"]);
            let product = s(&it["product"]);
            // ochrana proti nesmyslům / pokusům o cesty mimo Assets
            let bad = |t: &str| t.is_empty() || t.contains("..") || t.contains([':', '/', '\\']);
            if bad(&provider) || bad(&product) {
                continue;
            }
            let blueprints: Vec<String> = it["blueprints"]
                .as_array()
                .map(|a| a.iter().filter_map(|b| b.as_str()).filter(|b| !b.contains("..")).map(str::to_string).collect())
                .unwrap_or_default();
            if blueprints.is_empty() {
                continue;
            }
            items.push(ListItem {
                provider,
                product,
                folder_missing: it["folder_missing"].as_bool().unwrap_or(false),
                incomplete: it["incomplete"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|b| b.as_str()).filter(|b| blueprints.iter().any(|x| x == b)).map(str::to_string).collect())
                    .unwrap_or_default(),
                blueprints,
            });
        }
        Ok(MissingList {
            route_name: s(&v["route"]["name"]),
            route_guid: s(&v["route"]["guid"]),
            created: s(&v["created"]),
            app_version: s(&v["app_version"]),
            scope_desc: s(&v["scope"]),
            items,
            merged: 1,
        })
    }

    /// Sloučí několik seznamů (např. od více kamarádů nebo z více tratí) do jednoho.
    /// Stejné objekty se spojí, takže se vyexportují jen jednou.
    pub fn merge(lists: Vec<MissingList>) -> MissingList {
        if lists.len() == 1 {
            return lists.into_iter().next().unwrap();
        }
        let n = lists.len();
        let mut map: std::collections::BTreeMap<(String, String), ListItem> = Default::default();
        let mut names: Vec<String> = Vec::new();
        let mut scopes: Vec<String> = Vec::new();
        let app_version = lists.first().map(|l| l.app_version.clone()).unwrap_or_default();
        let created = lists.first().map(|l| l.created.clone()).unwrap_or_default();
        for l in lists {
            if !l.route_name.is_empty() && !names.contains(&l.route_name) {
                names.push(l.route_name.clone());
            }
            if !l.scope_desc.is_empty() && !scopes.contains(&l.scope_desc) {
                scopes.push(l.scope_desc.clone());
            }
            for it in l.items {
                let k = (it.provider.to_lowercase(), it.product.to_lowercase());
                match map.get_mut(&k) {
                    Some(e) => {
                        e.folder_missing |= it.folder_missing;
                        for b in it.incomplete {
                            if !e.incomplete.iter().any(|x| x.eq_ignore_ascii_case(&b)) {
                                e.incomplete.push(b);
                            }
                        }
                        for b in it.blueprints {
                            if !e.blueprints.iter().any(|x| x.eq_ignore_ascii_case(&b)) {
                                e.blueprints.push(b);
                            }
                        }
                    }
                    None => {
                        map.insert(k, it);
                    }
                }
            }
        }
        MissingList {
            route_name: match names.len() {
                1 => names.remove(0),
                2 | 3 => names.join(" + "),
                _ => trf!("Více seznamů ({n})", "Several lists ({n})"),
            },
            route_guid: String::new(),
            created,
            app_version,
            scope_desc: scopes.join("; "),
            items: map.into_values().collect(),
            merged: n,
        }
    }

    pub fn to_refs(&self) -> RefSet {
        let mut r = RefSet::default();
        for i in &self.items {
            for b in &i.blueprints {
                r.add(&i.provider, &i.product, Some(b));
            }
        }
        r
    }

    pub fn source(&self) -> ListSource {
        ListSource {
            created: self.created.clone(),
            app_version: self.app_version.clone(),
            objects: self.objects(),
            scope_desc: self.scope_desc.clone(),
            lists: self.merged,
        }
    }
}

/// Analýza na PC 2 podle importovaného seznamu.
pub fn analyze_list(
    rw: &Path,
    list: &MissingList,
    rules: &crate::dlc::Rules,
    wl: &crate::dlc::Whitelist,
    progress: crate::scan::Progress,
) -> Result<Analysis, String> {
    if list.items.is_empty() {
        return Err(tr!("Seznam je prázdný – na prvním PC nic nechybí.", "The list is empty – nothing is missing on the first PC.").into());
    }
    let route = crate::scan::RouteInfo {
        guid: list.route_guid.clone(),
        dir: std::path::PathBuf::new(),
        name: if list.route_name.is_empty() { "seznam".into() } else { list.route_name.clone() },
        official: true, // trať samotnou v tomto režimu nikdy nepřikládáme
    };
    let run = |refs: RefSet| {
        crate::scan::resolve_refs(
            rw,
            route.clone(),
            crate::scan::Scope::Route { include_scenarios: false },
            refs,
            0,
            Vec::new(),
            rules,
            wl,
            progress,
            Some(list.source()),
        )
    };
    let first = run(list.to_refs())?;
    // Objekty, kterým na PC 1 chyběla textura nebo model, mají smysl jen tehdy, když jsou
    // tady celé. Jsou-li i tady neúplné (typicky vlastní seznam načtený na stejném PC),
    // nepřenáší se – ani s tím, co potřebují – a zůstanou mezi chybějícími.
    let broken = broken_here(list, &first);
    if broken.is_empty() {
        return Ok(first);
    }
    let mut refs = RefSet::default();
    for i in &list.items {
        let k = crate::scan::key(&i.provider, &i.product);
        // složka zůstane v analýze, i kdyby z ní nezbyl žádný objekt
        refs.add(&i.provider, &i.product, None);
        for b in &i.blueprints {
            if !broken.contains(&(k.clone(), crate::scan::norm_path(b))) {
                refs.add(&i.provider, &i.product, Some(b));
            }
        }
    }
    let mut a = run(refs)?;
    for p in &mut a.products {
        let k = crate::scan::key(&p.provider, &p.product);
        for (_, bp) in broken.iter().filter(|(bk, _)| *bk == k) {
            if p.blueprints.insert(bp.clone()) {
                p.missing.push(bp.clone());
            }
        }
    }
    Ok(a)
}

/// Objekty, které seznam vede jako neúplné a které jsou neúplné (nebo chybí) i tady.
fn broken_here(list: &MissingList, a: &Analysis) -> std::collections::HashSet<(crate::scan::Key, String)> {
    let mut out = std::collections::HashSet::new();
    for i in &list.items {
        let k = crate::scan::key(&i.provider, &i.product);
        let Some(p) = a.products.iter().find(|p| crate::scan::key(&p.provider, &p.product) == k) else { continue };
        for b in &i.incomplete {
            let n = crate::scan::norm_path(b);
            if p.missing.contains(&n) || p.incomplete.contains_key(&n) {
                out.insert((k.clone(), n));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(folders: usize, per: usize) -> MissingList {
        let items = (0..folders)
            .map(|f| ListItem {
                provider: "CS_addon".into(),
                product: format!("Slozka_{f}"),
                folder_missing: f % 3 == 0,
                blueprints: (0..per).map(|b| format!("scenery\\objekt_{b}.xml")).collect(),
                incomplete: Vec::new(),
            })
            .collect();
        MissingList {
            route_name: "Test".into(),
            route_guid: String::new(),
            created: String::new(),
            app_version: String::new(),
            scope_desc: String::new(),
            items,
            merged: 1,
        }
    }

    #[test]
    fn text_small_is_complete() {
        let t = sample(2, 3).to_text(Some(2000));
        assert!(t.contains("```") && t.ends_with("```"));
        assert!(t.contains("Assets\\CS_addon\\Slozka_0 (3 objekty)"));
        assert!(t.contains("    scenery\\objekt_2.xml"));
        assert!(!t.contains("dalších"));
    }

    fn blueprint(geometry: &str, child: Option<&str>) -> String {
        let child = child
            .map(|c| format!("<Children><cBlueprintID><Provider>TestTvurce</Provider><Product>Balik</Product><BlueprintID>{c}</BlueprintID></cBlueprintID></Children>"))
            .unwrap_or_default();
        format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><cBlueprintLoader><Blueprint><cSceneryBlueprint><Name>x</Name><GeometryID>TestTvurce\\Balik\\{geometry}</GeometryID>{child}</cSceneryBlueprint></Blueprint></cBlueprintLoader>")
    }

    /// Vlastní seznam načtený na stejném PC: objekt bez modelu se nenabídne (ani s tím,
    /// co potřebuje), úplný objekt ano a složka jen s archivem .ap se nekopíruje.
    #[test]
    fn incomplete_here_is_not_offered() {
        use std::fs;
        let rw = std::env::temp_dir().join(format!("exportrw_list_{}", std::process::id()));
        let _ = fs::remove_dir_all(&rw);
        let d = rw.join("Assets").join("TestTvurce").join("Balik");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("rozbity.xml"), blueprint("rozbity.igs", Some("zavislost.xml"))).unwrap();
        fs::write(d.join("zavislost.xml"), blueprint("zavislost.igs", None)).unwrap();
        fs::write(d.join("zavislost.igs"), b"model").unwrap();
        fs::write(d.join("cely.xml"), blueprint("cely.igs", None)).unwrap();
        fs::write(d.join("cely.igs"), b"model").unwrap();
        let ap_dir = rw.join("Assets").join("TestTvurce").join("Archiv");
        fs::create_dir_all(&ap_dir).unwrap();
        {
            let mut z = zip::ZipWriter::new(fs::File::create(ap_dir.join("data.ap")).unwrap());
            z.start_file("jiny.xml", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, b"<x/>").unwrap();
            z.finish().unwrap();
        }
        let item = |product: &str, bps: &[&str], inc: &[&str]| ListItem {
            provider: "TestTvurce".into(),
            product: product.into(),
            folder_missing: false,
            blueprints: bps.iter().map(|s| s.to_string()).collect(),
            incomplete: inc.iter().map(|s| s.to_string()).collect(),
        };
        let mut list = sample(0, 0);
        list.items = vec![
            item("Balik", &["rozbity.xml", "cely.xml"], &["rozbity.xml"]),
            item("Archiv", &["chybi.xml"], &[]),
        ];
        let rules = crate::dlc::Settings::default().rules();
        let wl = crate::dlc::Whitelist::default();
        let a = analyze_list(&rw, &list, &rules, &wl, &|_, _| {}).unwrap();
        let get = |q: &str| a.products.iter().find(|p| p.product == q).unwrap();

        let b = get("Balik");
        assert_eq!(b.status(), Status::Copy);
        assert!(b.missing.contains(&"rozbity.xml".to_string()));
        assert!(!b.blueprints.contains("zavislost.xml"), "závislost rozbitého objektu se nepřibalí");
        assert!(b.needed.keys().any(|f| f == "cely.igs"));
        assert!(!b.needed.keys().any(|f| f.starts_with("zavislost")));
        assert_eq!(get("Archiv").status(), Status::NotInstalled, ".ap bez potřebného objektu");

        // jen rozbitý objekt -> nic ke kopírování
        list.items = vec![item("Balik", &["rozbity.xml"], &["rozbity.xml"])];
        let a = analyze_list(&rw, &list, &rules, &wl, &|_, _| {}).unwrap();
        assert_eq!(a.products.iter().find(|p| p.product == "Balik").unwrap().status(), Status::NotInstalled);
        fs::remove_dir_all(&rw).unwrap();
    }

    #[test]
    fn text_always_fits_limit() {
        for (f, p) in [(5, 40), (30, 10), (200, 5), (1000, 1)] {
            let l = sample(f, p);
            let t = l.to_text(Some(2000));
            assert!(t.chars().count() <= 2000, "{f}x{p}: {}", t.chars().count());
            assert!(t.ends_with("```"));
            // bez limitu je seznam celý
            let full = l.to_text(None);
            assert_eq!(full.matches("scenery\\objekt_").count(), (0..f).filter(|i| i % 3 != 0).count() * p);
        }
    }
}
