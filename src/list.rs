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

impl MissingList {
    pub fn objects(&self) -> usize {
        self.items.iter().map(|i| i.blueprints.len()).sum()
    }

    /// Kolik objektů by šlo do seznamu (bez sestavování celého seznamu).
    pub fn count(a: &Analysis) -> usize {
        a.products
            .iter()
            .map(|p| match p.status() {
                Status::NotInstalled => p.blueprints.len(),
                Status::Copy | Status::Excluded | Status::SuspectedDlc => p.missing.len(),
                Status::KnownDlc | Status::Unused => 0,
            })
            .sum()
    }

    /// Sestaví seznam z výsledku analýzy: celé chybějící složky + chybějící objekty
    /// v nainstalovaných složkách. DLC se do seznamu nedává (stejně by se nepřeneslo).
    pub fn from_analysis(a: &Analysis) -> MissingList {
        let mut items = Vec::new();
        for p in &a.products {
            let bps: Vec<String> = match p.status() {
                Status::NotInstalled => p.blueprints.iter().cloned().collect(),
                Status::Copy | Status::Excluded | Status::SuspectedDlc => p.missing.clone(),
                Status::KnownDlc | Status::Unused => Vec::new(),
            };
            if bps.is_empty() {
                continue;
            }
            items.push(ListItem {
                provider: p.provider.clone(),
                product: p.product.clone(),
                folder_missing: !p.installed(),
                blueprints: bps,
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
        std::fs::write(path, text).map_err(|e| format!("Nelze uložit seznam: {e}"))
    }

    pub fn load(path: &Path) -> Result<MissingList, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("Nelze načíst seznam: {e}"))?;
        let text = crate::xml::decode_text(&bytes);
        let v: Value = serde_json::from_str(&text).map_err(|_| "Soubor není platný seznam (JSON).".to_string())?;
        if v["format"].as_str() != Some(FORMAT) {
            return Err("Tohle není seznam z TS Objekty Export.".into());
        }
        let s = |x: &Value| x.as_str().unwrap_or("").to_string();
        let mut items = Vec::new();
        for it in v["missing"].as_array().ok_or("Seznam neobsahuje položky.")? {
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
                _ => format!("Více seznamů ({n})"),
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
        return Err("Seznam je prázdný – na prvním PC nic nechybí.".into());
    }
    let route = crate::scan::RouteInfo {
        guid: list.route_guid.clone(),
        dir: std::path::PathBuf::new(),
        name: if list.route_name.is_empty() { "seznam".into() } else { list.route_name.clone() },
        official: true, // trať samotnou v tomto režimu nikdy nepřikládáme
    };
    crate::scan::resolve_refs(
        rw,
        route,
        crate::scan::Scope::Route { include_scenarios: false },
        list.to_refs(),
        0,
        Vec::new(),
        rules,
        wl,
        progress,
        Some(list.source()),
    )
}
