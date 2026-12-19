#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod changelog;
mod dlc;
mod export;
mod import;
mod list;
mod scan;
mod serz;
mod update;
mod window_icon;
mod xml;

use eframe::egui::{self, Color32, RichText};
use export::{fmt_size, ExportOptions, ExportResult};
use scan::{Analysis, RouteInfo, Scope, Status};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

const START_WARNING_EN: &str = "\
COPIED OBJECTS ARE FOR YOUR PERSONAL USE ONLY.

• The program puts the objects used by the selected route into a separate folder
  and a ZIP archive (e.g. for a backup or moving them to another PC of your own).

• The program NEVER copies objects from DLC or other official or paid content
  (Dovetail Games / RSC / Kuju and other paid packs). Such folders are listed
  separately in the README as not used.

• The copied objects belong to their authors. Without their permission you must
  not distribute them further, upload them to the internet or sell them.";

const START_WARNING: &str = "\
ZKOPÍROVANÉ OBJEKTY JSOU JEN PRO VAŠI OSOBNÍ POTŘEBU.

• Program vyčlení objekty, které používá vybraná trať, do samostatné složky
  a ZIP archivu (např. pro zálohu nebo přenos na jiný vlastní počítač).

• Program NIKDY nekopíruje objekty z DLC ani z jiného oficiálního či placeného
  obsahu (Dovetail Games / RSC / Kuju a další placené balíčky). Takové složky
  jsou v README uvedeny zvlášť jako nepoužité.

• Zkopírované objekty patří jejich autorům. Bez jejich svolení je nesmíte dále
  šířit, nahrávat na internet ani prodávat.";

enum Msg {
    Progress(String, f32),
    Analysis(Result<Analysis, String>),
    Export(Result<ExportResult, String>),
    /// Hromadný export „ZIP pro každou trať“: (název trati, výsledek).
    Batch(Vec<(String, Result<ExportResult, String>)>),
    UpdateAvailable(update::UpdateInfo),
    UpdateStarted(Result<(), String>),
    /// Které tratě používají jednotlivé složky.
    RouteUsage(Result<std::collections::HashMap<scan::Key, Vec<String>>, String>),
    /// Nahrání ZIPu: porovnání s diskem / výsledek nahrání / vrácení nahrání.
    ZipPlan(Result<import::Plan, String>),
    ZipDone(Result<import::Done, String>),
    Undo(Result<String, String>),
}

/// Akce z okna nahrání ZIPu.
enum ZipAct {
    Apply,
    Close,
    Undo,
    Check(String),
}

struct App {
    accepted: bool,
    agree: bool,
    rw_path: String,
    routes: Vec<RouteInfo>,
    sel: Option<usize>,
    /// Více tratí najednou
    multi: bool,
    multi_sel: std::collections::BTreeSet<usize>,
    route_filter: String,
    /// true = při exportu více tratí udělat ZIP pro každou trať zvlášť
    split_export: bool,
    last_batch: Option<Vec<(String, Result<ExportResult, String>)>>,
    /// true = analyzovat jen scénáře (lokomotivy a vozy)
    scen_mode: bool,
    scenarios: Vec<(String, String)>,
    /// None = všechny scénáře
    scen_sel: Option<usize>,
    /// zpráva o uložení seznamu chybějících objektů
    list_saved: Option<String>,
    include_scenarios: bool,
    include_route: bool,
    delete_folder: bool,
    only_needed: bool,
    out_dir: String,
    rules: dlc::Rules,
    /// Vlastní DLC, vynechaní tvůrci a složky, výjimky, potvrzený freeware (nastaveni.dat).
    settings: dlc::Settings,
    /// Otevřené okno „Nastavení“.
    show_settings: bool,
    /// Políčko pro přidání DLC v okně nastavení + případná chyba.
    new_dlc: String,
    new_dlc_err: Option<String>,
    /// Políčko pro přidání vynechání v okně nastavení + případná chyba.
    new_excl: String,
    new_excl_err: Option<String>,
    /// Informace dole v okně (např. že je potřeba znovu spustit analýzu).
    notice: Option<String>,
    /// Názvy tvůrců a složek z Assets pro našeptávač (a pro jejich zápis s velkými písmeny),
    /// načtené pro složku RailWorks `asset_names_for`.
    asset_names: Vec<String>,
    asset_map: std::collections::HashMap<String, String>,
    asset_names_for: String,
    /// rozbalené řádky tabulky (Assets\Poskytovatel\Produkt malými písmeny)
    expanded: HashSet<String>,
    /// naměřená výška ovládání pod tabulkou výsledků
    below_h: f32,
    table_filter: String,
    table_view: View,
    /// zpráva po zkopírování / uložení textového seznamu chybějících
    text_msg: Option<String>,
    analysis: Option<Analysis>,
    busy: bool,
    progress: (String, f32),
    error: Option<String>,
    last_export: Option<ExportResult>,
    update: Option<update::UpdateInfo>,
    update_checked: bool,
    /// Otevřené okno „Co je nového“ (update log).
    show_log: bool,
    /// Které tratě (i se scénáři) používají jednotlivé složky – zjišťuje se na vyžádání.
    route_usage: Option<std::collections::HashMap<scan::Key, Vec<String>>>,
    /// Okno „Na kterých tratích se používá“: (tvůrce, složka).
    usage_window: Option<(String, String)>,
    /// Nahrání ZIPu: porovnání s diskem, zaškrtnuté jiné verze k přepsání, výsledek.
    zip_plan: Option<import::Plan>,
    zip_overwrite: HashSet<usize>,
    zip_filter: String,
    zip_done: Option<import::Done>,
    /// Poslední nahrání, které jde vrátit (složka zálohy, popis), a potvrzení vrácení.
    last_import: Option<(PathBuf, String)>,
    confirm_undo: bool,
    /// Analýza spuštěná po nahrání ZIPu – ukáže se, co trati ještě chybí.
    check_after_import: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        let rw = scan::detect_railworks().map(|p| p.display().to_string()).unwrap_or_default();
        let settings = dlc::Settings::load();
        // naposledy použitá výstupní složka, jinak Dokumenty\TS_export
        let out = load_out_dir().unwrap_or_else(|| {
            std::env::var("USERPROFILE")
                .map(|u| PathBuf::from(u).join("Documents").join("TS_export").display().to_string())
                .unwrap_or_default()
        });
        let mut app = App {
            accepted: false,
            agree: false,
            rw_path: rw,
            routes: Vec::new(),
            sel: None,
            multi: false,
            multi_sel: Default::default(),
            route_filter: String::new(),
            split_export: false,
            last_batch: None,
            scen_mode: false,
            scenarios: Vec::new(),
            scen_sel: None,
            list_saved: None,
            include_scenarios: true,
            include_route: false,
            delete_folder: false,
            only_needed: true,
            out_dir: out,
            rules: settings.rules(),
            settings,
            show_settings: false,
            new_dlc: String::new(),
            new_dlc_err: None,
            new_excl: String::new(),
            new_excl_err: None,
            notice: None,
            asset_names: Vec::new(),
            asset_map: Default::default(),
            asset_names_for: String::new(),
            expanded: HashSet::new(),
            below_h: 140.0,
            table_filter: String::new(),
            table_view: View::All,
            text_msg: None,
            analysis: None,
            busy: false,
            progress: (String::new(), 0.0),
            error: None,
            last_export: None,
            update: None,
            update_checked: false,
            show_log: false,
            route_usage: None,
            usage_window: None,
            zip_plan: None,
            zip_overwrite: HashSet::new(),
            zip_filter: String::new(),
            zip_done: None,
            last_import: import::last_import(),
            confirm_undo: false,
            check_after_import: false,
            tx,
            rx,
        };
        app.load_routes();
        app
    }

    /// Znovu načte tratě (např. po nahrání ZIPu s tratí) a nechá vybranou trať i výsledky.
    fn reload_routes_keep(&mut self) {
        let sel = self.sel.and_then(|i| self.routes.get(i)).map(|r| r.guid.clone());
        let keep = self.analysis.take();
        let err = self.error.take();
        self.load_routes();
        if let Some(i) = sel.and_then(|g| self.routes.iter().position(|r| r.guid == g)) {
            self.sel = Some(i);
            self.load_scenarios();
        }
        self.analysis = keep;
        if self.error.is_none() {
            self.error = err;
        }
    }

    fn load_routes(&mut self) {
        self.route_usage = None;
        self.routes = scan::list_routes(&PathBuf::from(&self.rw_path));
        self.sel = if self.routes.is_empty() { None } else { Some(0) };
        self.multi_sel.clear();
        self.load_scenarios();
        self.analysis = None;
        self.error = if self.rw_path.is_empty() {
            Some(tr!("Nenašel jsem instalaci RailWorks – vyberte ji ručně.", "RailWorks installation not found – please select it manually.").into())
        } else if self.routes.is_empty() {
            Some(tr!("V této složce nejsou žádné tratě (Content\\Routes).", "There are no routes in this folder (Content\\Routes).").into())
        } else {
            None
        };
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Progress(t, f) => self.progress = (t, f),
                Msg::UpdateAvailable(u) => self.update = Some(u),
                Msg::UpdateStarted(r) => {
                    self.busy = false;
                    if let Err(e) = r {
                        self.error = Some(trf!("Aktualizace selhala: {e}", "Update failed: {e}"));
                    }
                }
                Msg::RouteUsage(r) => {
                    self.busy = false;
                    match r {
                        Ok(u) => self.route_usage = Some(u),
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::ZipPlan(r) => {
                    self.busy = false;
                    match r {
                        Ok(p) => {
                            self.zip_plan = Some(p);
                            self.zip_overwrite.clear();
                            self.zip_filter.clear();
                        }
                        Err(e) => self.error = Some(trf!("ZIP nejde přečíst: {e}", "Can't read the ZIP: {e}")),
                    }
                }
                Msg::ZipDone(r) => {
                    self.busy = false;
                    self.last_import = import::last_import();
                    // soubory v RailWorks se změnily
                    self.route_usage = None;
                    self.asset_names_for.clear();
                    match r {
                        Ok(d) => {
                            self.zip_plan = None;
                            if d.routes_added {
                                self.reload_routes_keep();
                            }
                            self.zip_done = Some(d);
                        }
                        Err(e) => {
                            self.error = Some(trf!(
                                "Nahrání selhalo: {e}. Co se stihlo nahrát, jde vrátit tlačítkem ↶ vedle „Nahrát ZIP“.", "Install failed: {e}. What was installed so far can be undone with the ↶ button next to “Install ZIP”."
                            ))
                        }
                    }
                }
                Msg::Undo(r) => {
                    self.busy = false;
                    self.confirm_undo = false;
                    self.zip_done = None;
                    self.last_import = import::last_import();
                    self.route_usage = None;
                    self.asset_names_for.clear();
                    match r {
                        Ok(m) => self.notice = Some(m),
                        Err(e) => self.error = Some(e),
                    }
                    self.reload_routes_keep();
                }
                Msg::Analysis(r) => {
                    self.busy = false;
                    match r {
                        Ok(a) => {
                            if self.check_after_import && still_missing(&a) > 0 {
                                self.table_view = View::Missing;
                            }
                            self.analysis = Some(a);
                            self.expanded.clear();
                            self.text_msg = None;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::Batch(v) => {
                    self.busy = false;
                    self.error = None;
                    self.last_batch = Some(v);
                }
                Msg::Export(r) => {
                    self.busy = false;
                    match r {
                        Ok(x) => {
                            self.last_export = Some(x);
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        }
    }

    fn progress_fn(&self, ctx: &egui::Context) -> impl Fn(&str, f32) + Sync + Send + 'static {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        move |m: &str, f: f32| {
            let _ = tx.send(Msg::Progress(m.to_string(), f));
            ctx.request_repaint();
        }
    }

    fn start_update_check(&mut self, ctx: &egui::Context) {
        self.update_checked = true;
        if !update::enabled() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Ok(Some(info)) = update::check() {
                let _ = tx.send(Msg::UpdateAvailable(info));
                ctx.request_repaint();
            }
        });
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        let Some(info) = self.update.clone() else { return };
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.error = None;
        self.progress = (tr!("Připravuji aktualizaci…", "Preparing the update…").into(), 0.0);
        std::thread::spawn(move || {
            let r = update::download_and_run(&info, &prog);
            let ok = r.is_ok();
            let _ = tx.send(Msg::UpdateStarted(r));
            if ok {
                // instalátor čeká, až se aplikace zavře, pak ji nahradí a znovu spustí
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx2.request_repaint();
        });
    }

    fn load_scenarios(&mut self) {
        self.scenarios = self.sel.map(|i| scan::list_scenarios(&self.routes[i])).unwrap_or_default();
        self.scen_sel = None;
    }

    /// Tratě, které se mají analyzovat (jedna, nebo vybrané při „více tratí najednou“).
    fn chosen_routes(&self) -> Vec<RouteInfo> {
        if self.multi {
            self.multi_sel.iter().filter_map(|&i| self.routes.get(i).cloned()).collect()
        } else {
            self.sel.and_then(|i| self.routes.get(i).cloned()).into_iter().collect()
        }
    }

    fn scope(&self) -> Scope {
        if self.scen_mode && self.multi {
            Scope::Scenarios { only: None }
        } else if self.scen_mode {
            Scope::Scenarios { only: self.scen_sel.and_then(|i| self.scenarios.get(i).cloned()) }
        } else {
            Scope::Route { include_scenarios: self.include_scenarios }
        }
    }

    /// PC 1: uloží seznam objektů, které tady chybí, pro druhý PC.
    fn save_list(&mut self) {
        let Some(a) = &self.analysis else { return };
        let l = list::MissingList::from_analysis(a);
        let name = format!("{}_chybi.json", export::sanitize(&a.route.name));
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr!("Uložit seznam chybějících objektů", "Save the list of missing objects"))
            .add_filter(tr!("Seznam objektů (JSON)", "Object list (JSON)"), &["json"])
            .set_file_name(&name)
            .save_file()
        else {
            return;
        };
        match l.save(&path) {
            Ok(()) => {
                self.error = None;
                self.list_saved = Some(trf!(
                    "Seznam uložen ({} objektů v {} složkách): {}", "List saved ({} objects in {} folders): {}",
                    l.objects(),
                    l.items.len(),
                    path.display()
                ));
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// PC 2: načte seznam z jiného PC a dohledá ty objekty tady.
    fn start_import(&mut self, ctx: &egui::Context, paths: Option<Vec<PathBuf>>) {
        let paths = match paths {
            Some(p) => p,
            None => {
                let Some(p) = rfd::FileDialog::new()
                    .set_title(tr!("Načíst seznamy chybějících objektů z jiného PC (lze vybrat více)", "Load lists of missing objects from another PC (you can select several)"))
                    .add_filter(tr!("Seznam objektů (JSON)", "Object list (JSON)"), &["json"])
                    .pick_files()
                else {
                    return;
                };
                p
            }
        };
        self.check_after_import = false;
        let mut lists = Vec::new();
        for p in &paths {
            match list::MissingList::load(p) {
                Ok(l) => lists.push(l),
                Err(e) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.error = Some(format!("{name}: {e}"));
                    return;
                }
            }
        }
        if lists.is_empty() {
            return;
        }
        let l = list::MissingList::merge(lists);
        let rw = PathBuf::from(&self.rw_path);
        self.rules = self.settings.rules();
        let rules = self.rules.clone();
        let wl = self.settings.freeware_list();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.analysis = None;
        self.notice = None;
        self.last_export = None;
        self.list_saved = None;
        self.error = None;
        self.progress = (tr!("Načítám seznam…", "Loading the list…").into(), 0.0);
        std::thread::spawn(move || {
            let r = list::analyze_list(&rw, &l, &rules, &wl, &prog);
            let _ = tx.send(Msg::Analysis(r));
            ctx2.request_repaint();
        });
    }

    /// Zjistí, které tratě (i se scénáři) používají jednotlivé složky. Trvá i pár minut.
    fn start_route_usage(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let rw = PathBuf::from(&self.rw_path);
        self.rules = self.settings.rules();
        let rules = self.rules.clone();
        let wl = self.settings.freeware_list();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.error = None;
        self.progress = (tr!("Zjišťuji, které tratě složky používají…", "Finding out which routes use the folders…").into(), 0.0);
        std::thread::spawn(move || {
            let r = scan::route_usage(&rw, &rules, &wl, &prog);
            let _ = tx.send(Msg::RouteUsage(r));
            ctx2.request_repaint();
        });
    }

    /// Nahrání ZIPu: nejdřív jen porovná obsah se soubory v RailWorks (nic nezapisuje).
    fn start_zip(&mut self, ctx: &egui::Context, paths: Option<Vec<PathBuf>>) {
        if self.busy {
            return;
        }
        let paths = match paths {
            Some(p) => p,
            None => {
                let Some(p) = rfd::FileDialog::new()
                    .set_title(tr!("Nahrát ZIP s objekty do RailWorks (lze vybrat více)", "Install a ZIP with objects into RailWorks (you can select several)"))
                    .add_filter(tr!("ZIP s objekty", "ZIP with objects"), &["zip"])
                    .pick_files()
                else {
                    return;
                };
                p
            }
        };
        if paths.is_empty() {
            return;
        }
        let rw = PathBuf::from(&self.rw_path);
        if !rw.join("Assets").is_dir() {
            self.error = Some(tr!("Nejdřív vyberte složku RailWorks.", "Select the RailWorks folder first.").into());
            return;
        }
        self.rules = self.settings.rules();
        let rules = self.rules.clone();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.error = None;
        self.notice = None;
        self.zip_plan = None;
        self.zip_done = None;
        self.progress = (tr!("Čtu ZIP…", "Reading the ZIP…").into(), 0.0);
        std::thread::spawn(move || {
            let r = import::plan(&rw, &paths, &rules, &prog);
            let _ = tx.send(Msg::ZipPlan(r));
            ctx2.request_repaint();
        });
    }

    fn apply_zip(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.zip_plan.clone() else { return };
        let ow = self.zip_overwrite.clone();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.error = None;
        self.progress = (tr!("Nahrávám do RailWorks…", "Installing into RailWorks…").into(), 0.0);
        std::thread::spawn(move || {
            let r = import::apply(&plan, &ow, &prog);
            let _ = tx.send(Msg::ZipDone(r));
            ctx2.request_repaint();
        });
    }

    fn start_undo(&mut self, ctx: &egui::Context) {
        let Some((dir, _)) = self.last_import.clone() else { return };
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        self.busy = true;
        self.error = None;
        self.progress = (tr!("Vracím nahrání…", "Undoing the install…").into(), 0.5);
        std::thread::spawn(move || {
            let r = import::undo(&dir);
            let _ = tx.send(Msg::Undo(r));
            ctx2.request_repaint();
        });
    }

    /// Po nahrání ZIPu: analyzuje trať a ukáže, co jí ještě chybí.
    fn check_route(&mut self, ctx: &egui::Context, guid: &str) {
        let Some(i) = self.routes.iter().position(|r| r.guid.eq_ignore_ascii_case(guid)) else { return };
        self.multi = false;
        self.scen_mode = false;
        self.sel = Some(i);
        self.load_scenarios();
        self.include_scenarios = true;
        self.zip_done = None;
        self.start_analysis(ctx);
        self.check_after_import = true;
    }

    /// Soubory přetažené do okna: ZIP = nahrát do RailWorks, JSON = seznam z jiného PC.
    fn handle_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.busy {
            self.notice = Some(tr!("Počkejte, až doběhne právě spuštěná akce, a pak soubor přetáhněte znovu.", "Wait until the running task finishes, then drop the file again.").into());
            return;
        }
        let ext = |p: &PathBuf| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let zips: Vec<PathBuf> = paths.iter().filter(|p| ext(p) == "zip").cloned().collect();
        let jsons: Vec<PathBuf> = paths.iter().filter(|p| ext(p) == "json").cloned().collect();
        if !zips.is_empty() {
            self.start_zip(ctx, Some(zips));
            if !jsons.is_empty() {
                self.notice = Some(tr!("Seznamy .json přetáhněte zvlášť – teď se nahrávají ZIPy.", "Drop the .json lists separately – the ZIPs are being installed now.").into());
            }
        } else if !jsons.is_empty() {
            self.start_import(ctx, Some(jsons));
        } else {
            self.error = Some(tr!("Přetáhnout jde ZIP s objekty nebo seznam chybějících objektů (.json).", "You can drop a ZIP with objects or a list of missing objects (.json).").into());
        }
    }

    /// Okno „Na kterých tratích se používá“.
    fn usage_window_ui(&mut self, ctx: &egui::Context) {
        let Some((prov, prod)) = self.usage_window.clone() else { return };
        let mut open = true;
        let mut recompute = false;
        egui::Window::new(tr!("Na kterých tratích se používá", "Which routes use it"))
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.strong(format!("Assets\\{prov}\\{prod}"));
                ui.add_space(4.0);
                match &self.route_usage {
                    Some(u) => match u.get(&scan::key(&prov, &prod)) {
                        Some(v) => {
                            ui.label(trf!(
                                "Používá ji {} tratí (přímo nebo přes jiný objekt, počítají se i scénáře):", "Used by {} routes (directly or through another object, scenarios included):",
                                v.len()
                            ));
                            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                for r in v {
                                    ui.label(format!("•  {r}"));
                                }
                            });
                        }
                        None => {
                            ui.label(tr!("Žádná nainstalovaná trať ani její scénáře ji nepoužívají.", "No installed route or its scenarios use it."));
                            ui.weak(tr!("Může jít třeba o vozidla, která používáte jen v jiných scénářích.", "It may be, for example, rolling stock you only use in other scenarios."));
                        }
                    },
                    None if self.busy => {
                        ui.label(tr!("Zjišťuji – procházím všechny tratě i se scénáři…", "Checking – going through all routes including scenarios…"));
                        ui.weak(tr!("Může to trvat pár minut, průběh je vidět dole v okně.", "This can take a few minutes, progress is shown at the bottom of the window."));
                    }
                    None => {
                        ui.label(tr!("Zatím nezjištěno.", "Not checked yet."));
                        if ui.add_enabled(!self.busy, egui::Button::new(tr!("🔎 Zjistit", "🔎 Check"))).clicked() {
                            recompute = true;
                        }
                    }
                }
                if self.route_usage.is_some() {
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(tr!("Zjistit znovu", "Check again")))
                        .on_hover_text(tr!("Např. po nahrání nových objektů nebo tratí", "E.g. after installing new objects or routes"))
                        .clicked()
                    {
                        recompute = true;
                    }
                }
            });
        if !open {
            self.usage_window = None;
        }
        if recompute {
            self.route_usage = None;
            self.start_route_usage(ctx);
        }
    }

    /// Okno nahrání ZIPu: porovnání s diskem (nové / stejné / jiná verze) a pak výsledek.
    fn zip_window(&mut self, ctx: &egui::Context) {
        if self.zip_plan.is_none() && self.zip_done.is_none() {
            return;
        }
        let green = Color32::from_rgb(60, 170, 80);
        let orange = Color32::from_rgb(230, 150, 40);
        let red = Color32::from_rgb(220, 60, 40);
        let mut open = true;
        let mut act: Option<ZipAct> = None;
        egui::Window::new(tr!("📦 Nahrát ZIP do RailWorks", "📦 Install ZIP into RailWorks"))
            .open(&mut open)
            .collapsible(false)
            .default_size([760.0, 520.0])
            .min_width(560.0)
            .show(ctx, |ui| {
                if let Some(d) = &self.zip_done {
                    if d.added + d.replaced == 0 {
                        ui.label(tr!("Nic se nenahrálo – všechno už jste měli.", "Nothing was installed – you already had everything."));
                    } else {
                        let rep = if d.replaced > 0 { trf!(", přepsáno {}", ", replaced {}", d.replaced) } else { String::new() };
                        ui.colored_label(
                            green,
                            RichText::new(trf!("✔ Nahráno {} nových souborů{rep} ({}).", "✔ Installed {} new files{rep} ({}).", d.added, fmt_size(d.bytes))).strong(),
                        );
                    }
                    if let Some(b) = &d.backup {
                        ui.horizontal(|ui| {
                            ui.weak(tr!("Záloha přepsaných souborů a záznam pro vrácení:", "Backup of replaced files and undo record:"));
                            if ui.small_button(tr!("Otevřít složku", "Open folder")).clicked() {
                                let _ = std::process::Command::new("explorer").arg(b).spawn();
                            }
                        });
                    }
                    ui.add_space(8.0);
                    ui.strong(tr!("Zkontrolovat trať", "Check the route"));
                    let known: Vec<(String, String)> = d
                        .routes
                        .iter()
                        .filter(|(g, _)| self.routes.iter().any(|r| r.guid.eq_ignore_ascii_case(g)))
                        .cloned()
                        .collect();
                    if !known.is_empty() {
                        ui.weak(tr!("Projde trať znovu a ukáže, jestli jí ještě něco chybí.", "Analyses the route again and shows whether anything is still missing."));
                        for (g, n) in known {
                            if ui.button(trf!("🔍 Zkontrolovat „{n}“", "🔍 Check “{n}”")).clicked() {
                                act = Some(ZipAct::Check(g));
                            }
                        }
                    } else {
                        ui.weak(if d.routes.is_empty() {
                            tr!("ZIP neříká, pro jakou trať je (vytvořila ho starší verze programu).", "The ZIP doesn't say which route it is for (it was made by an older version).")
                        } else {
                            tr!("Trať ze ZIPu tu není nainstalovaná.", "The route from the ZIP isn't installed here.")
                        });
                        if let Some(r) = self.sel.and_then(|i| self.routes.get(i)) {
                            if ui.button(trf!("🔍 Zkontrolovat vybranou trať „{}“", "🔍 Check the selected route “{}”", r.name)).clicked() {
                                act = Some(ZipAct::Check(r.guid.clone()));
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if d.backup.is_some()
                            && ui
                                .add_enabled(!self.busy, egui::Button::new(tr!("↶ Vrátit toto nahrání", "↶ Undo this install")))
                                .on_hover_text(tr!("Smaže nově nahrané soubory a obnoví přepsané ze zálohy", "Deletes the newly installed files and restores the replaced ones from the backup"))
                                .clicked()
                        {
                            act = Some(ZipAct::Undo);
                        }
                        if ui.button(tr!("Zavřít", "Close")).clicked() {
                            act = Some(ZipAct::Close);
                        }
                    });
                    return;
                }
                let Some(p) = &self.zip_plan else { return };
                use import::Kind;
                let names: Vec<String> =
                    p.zips.iter().map(|z| z.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
                ui.label(format!("ZIP: {}", names.join(", ")));
                if !p.routes.is_empty() {
                    let r: Vec<&str> = p.routes.iter().map(|(_, n)| n.as_str()).collect();
                    ui.label(trf!("Pro trať: {}", "For route: {}", r.join(", ")));
                }
                ui.add_space(4.0);
                let (nn, ns, nd) = (p.count(Kind::New), p.count(Kind::Same), p.count(Kind::Different));
                ui.colored_label(green, trf!("＋ Nové: {nn} souborů ({}) – nahrají se.", "＋ New: {nn} files ({}) – will be installed.", fmt_size(p.bytes(Kind::New))));
                ui.label(trf!("=  Stejné jako u vás: {ns} – přeskočí se.", "=  Same as yours: {ns} – skipped."));
                if nd > 0 {
                    ui.colored_label(
                        orange,
                        trf!("≠  Jiná verze než u vás: {nd} – vaše soubory se NEPŘEPÍŠOU, pokud u nich nezaškrtnete „přepsat“.", "≠  Different version than yours: {nd} – your files will NOT be replaced unless you tick “replace”."),
                    );
                }
                if !p.skipped_dlc.is_empty() {
                    let f: Vec<&str> = p.skipped_dlc.keys().map(String::as_str).collect();
                    ui.colored_label(red, trf!("✖ Nenahraje se – DLC nebo oficiální obsah: {}", "✖ Won't be installed – DLC or official content: {}", f.join(", ")));
                }
                if p.other > 0 {
                    ui.weak(trf!("Ostatní soubory v ZIPu (README apod.): {} – nenahrávají se.", "Other files in the ZIP (README etc.): {} – not installed.", p.other));
                }
                if nd > 0 {
                    ui.separator();
                    let q = self.zip_filter.trim().to_lowercase();
                    let diff: Vec<usize> = p
                        .entries
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| e.kind == Kind::Different && (q.is_empty() || e.rel.to_lowercase().contains(&q)))
                        .map(|(i, _)| i)
                        .collect();
                    ui.horizontal(|ui| {
                        ui.strong(tr!("Jiné verze", "Different versions"));
                        ui.add(egui::TextEdit::singleline(&mut self.zip_filter).hint_text(tr!("hledat…", "search…")).desired_width(160.0));
                        if ui.small_button(tr!("Přepsat vše zobrazené", "Replace all shown")).clicked() {
                            self.zip_overwrite.extend(diff.iter().copied());
                        }
                        if ui.small_button(tr!("Nic nepřepisovat", "Replace nothing")).clicked() {
                            self.zip_overwrite.clear();
                        }
                    });
                    let when = |t: Option<std::time::SystemTime>| t.map(export::fmt_date).unwrap_or_else(|| tr!("datum ?", "date ?").into());
                    let ww = [70.0, (ui.available_width() - 70.0 - 170.0 - 230.0 - 3.0 * COL_GAP).max(160.0), 170.0, 230.0];
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = COL_GAP;
                        for (i, h) in [tr!("Přepsat", "Replace"), tr!("Soubor", "File"), tr!("Váš", "Yours"), tr!("V ZIPu", "In ZIP")].iter().enumerate() {
                            cell(ui, ww[i], |ui| {
                                ui.strong(*h);
                            });
                        }
                    });
                    let row_h = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
                    egui::ScrollArea::vertical().id_salt("zipdiff").max_height(260.0).auto_shrink([false, true]).show_rows(
                        ui,
                        row_h,
                        diff.len(),
                        |ui, range| {
                            for &i in &diff[range] {
                                let e = &p.entries[i];
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = COL_GAP;
                                    cell(ui, ww[0], |ui| {
                                        let mut c = self.zip_overwrite.contains(&i);
                                        if ui.checkbox(&mut c, "").changed() {
                                            if c {
                                                self.zip_overwrite.insert(i);
                                            } else {
                                                self.zip_overwrite.remove(&i);
                                            }
                                        }
                                    });
                                    cell(ui, ww[1], |ui| {
                                        trunc_label(ui, &e.rel).on_hover_text(&e.rel);
                                    });
                                    cell(ui, ww[2], |ui| {
                                        ui.label(format!("{} · {}", when(e.local_time), fmt_size(e.local_size)));
                                    });
                                    cell(ui, ww[3], |ui| {
                                        ui.label(format!("{} · {}", when(e.zip_time), fmt_size(e.size)));
                                        if let (Some(z), Some(l)) = (e.zip_time, e.local_time) {
                                            let secs = |t: std::time::SystemTime| {
                                                t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
                                            };
                                            let d = secs(z) - secs(l);
                                            if d > 3 * 3600 {
                                                ui.colored_label(green, tr!("novější", "newer"));
                                            } else if d < -3 * 3600 {
                                                ui.colored_label(orange, tr!("starší", "older"));
                                            }
                                        }
                                    });
                                });
                            }
                        },
                    );
                }
                ui.separator();
                let n_ow = self.zip_overwrite.len();
                ui.horizontal(|ui| {
                    let label = if n_ow > 0 {
                        trf!("📥 Nahrát ({nn} nových, {n_ow} přepsat)", "📥 Install ({nn} new, {n_ow} replace)")
                    } else {
                        trf!("📥 Nahrát ({nn} nových)", "📥 Install ({nn} new)")
                    };
                    if ui.add_enabled(nn + n_ow > 0 && !self.busy, egui::Button::new(label)).clicked() {
                        act = Some(ZipAct::Apply);
                    }
                    if ui.button(tr!("Zrušit", "Cancel")).clicked() {
                        act = Some(ZipAct::Close);
                    }
                });
                if nn + n_ow == 0 {
                    ui.weak(tr!("Není co nahrát – všechno, co je v ZIPu, už máte.", "Nothing to install – you already have everything in the ZIP."));
                } else {
                    ui.weak(tr!("Přepsané soubory se zálohují a celé nahrání jde vrátit.", "Replaced files are backed up and the whole install can be undone."));
                }
            });
        if !open {
            act = Some(ZipAct::Close);
        }
        match act {
            Some(ZipAct::Apply) => self.apply_zip(ctx),
            Some(ZipAct::Close) => {
                self.zip_plan = None;
                self.zip_done = None;
            }
            Some(ZipAct::Undo) => self.confirm_undo = true,
            Some(ZipAct::Check(g)) => self.check_route(ctx, &g),
            None => {}
        }
    }

    /// Potvrzení „Vrátit poslední nahrání“.
    fn undo_window(&mut self, ctx: &egui::Context) {
        if !self.confirm_undo {
            return;
        }
        let Some((_, desc)) = self.last_import.clone() else {
            self.confirm_undo = false;
            return;
        };
        let (mut go, mut cancel) = (false, false);
        egui::Window::new(tr!("Vrátit nahrání ZIPu?", "Undo the ZIP install?"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(trf!("Vrátí se poslední nahrání ({desc}):", "The last install will be undone ({desc}):"));
                ui.label(tr!("•  soubory, které přidalo, se smažou,", "•  files it added will be deleted,"));
                ui.label(tr!("•  soubory, které přepsalo, se obnoví ze zálohy.", "•  files it replaced will be restored from the backup."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new(tr!("↶ Vrátit", "↶ Undo"))).clicked() {
                        go = true;
                    }
                    if ui.button(tr!("Zrušit", "Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            self.start_undo(ctx);
        }
        if cancel {
            self.confirm_undo = false;
        }
    }

    /// Přehled všech složek v Assets (bez trati) – pro nastavení, co se kopíruje.
    fn start_overview(&mut self, ctx: &egui::Context) {
        self.check_after_import = false;
        let rw = PathBuf::from(&self.rw_path);
        self.rules = self.settings.rules();
        let rules = self.rules.clone();
        let wl = self.settings.freeware_list();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.analysis = None;
        self.notice = None;
        self.last_export = None;
        self.last_batch = None;
        self.list_saved = None;
        self.error = None;
        self.progress = (tr!("Hledám složky v Assets…", "Looking for folders in Assets…").into(), 0.0);
        std::thread::spawn(move || {
            let r = scan::all_folders(&rw, &rules, &wl, &prog);
            let _ = tx.send(Msg::Analysis(r));
            ctx2.request_repaint();
        });
    }

    /// Načte názvy složek z Assets pro našeptávač (jen když se změnila složka RailWorks).
    fn ensure_asset_names(&mut self) {
        if self.asset_names_for == self.rw_path {
            return;
        }
        self.asset_names = scan::asset_names(&PathBuf::from(&self.rw_path));
        self.asset_map = self.asset_names.iter().map(|n| (n.to_lowercase(), n.clone())).collect();
        self.asset_names_for = self.rw_path.clone();
    }

    /// Zápis „tvůrce\složka“ tak, jak je v Assets (nastavení se ukládá malými písmeny).
    fn pretty(&self, lc: &str) -> String {
        self.asset_map.get(lc).cloned().unwrap_or_else(|| lc.to_string())
    }

    fn start_analysis(&mut self, ctx: &egui::Context) {
        let routes = self.chosen_routes();
        if routes.is_empty() {
            return;
        }
        self.check_after_import = false;
        self.last_batch = None;
        let rw = PathBuf::from(&self.rw_path);
        let scope = self.scope();
        self.list_saved = None;
        self.rules = self.settings.rules();
        let rules = self.rules.clone();
        let wl = self.settings.freeware_list();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.analysis = None;
        self.notice = None;
        self.last_export = None;
        self.error = None;
        self.progress = (tr!("Začínám…", "Starting…").into(), 0.0);
        std::thread::spawn(move || {
            let r = scan::analyze_many(&rw, &routes, &scope, &rules, &wl, &prog);
            let _ = tx.send(Msg::Analysis(r));
            ctx2.request_repaint();
        });
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        let Some(a) = self.analysis.clone() else { return };
        save_out_dir(&self.out_dir);
        let o = ExportOptions {
            out_dir: PathBuf::from(&self.out_dir),
            include_route: self.include_route,
            delete_folder: self.delete_folder,
            only_needed: self.only_needed,
        };
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.last_export = None;
        self.last_batch = None;
        self.error = None;
        if self.split_export && a.routes.len() > 1 {
            // ZIP pro každou trať: každou trať znovu projdeme zvlášť (vynechané složky
            // a potvrzený freeware jsou uložené v souborech, takže platí stejně).
            let rw = PathBuf::from(&self.rw_path);
            let rules = self.rules.clone();
            let wl = self.settings.freeware_list();
            std::thread::spawn(move || {
                let n = a.routes.len();
                let mut out = Vec::new();
                for (i, r) in a.routes.iter().enumerate() {
                    let sub = |m: &str, f: f32| {
                        prog(&format!("[{}/{n}] {}: {m}", i + 1, r.name), (i as f32 + f) / n as f32)
                    };
                    let half_a = |m: &str, f: f32| sub(m, f * 0.5);
                    let res = scan::analyze(&rw, r, &a.scope, &rules, &wl, &half_a).and_then(|single| {
                        let half_b = |m: &str, f: f32| sub(m, 0.5 + f * 0.5);
                        export::export(&single, &o, &half_b)
                    });
                    out.push((r.name.clone(), res));
                }
                let _ = tx.send(Msg::Batch(out));
                ctx2.request_repaint();
            });
            return;
        }
        std::thread::spawn(move || {
            let r = export::export(&a, &o, &prog);
            let _ = tx.send(Msg::Export(r));
            ctx2.request_repaint();
        });
    }

    fn warning_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                language_button(ui);
            });
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr!("⚠ VAROVÁNÍ", "⚠ WARNING")).size(30.0).strong().color(Color32::from_rgb(220, 50, 40)));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr!("ZKOPÍROVANÉ OBJEKTY JEN PRO OSOBNÍ POTŘEBU  •  DLC SE NIKDY NEKOPÍRUJE", "COPIED OBJECTS ARE FOR PERSONAL USE ONLY  •  DLC IS NEVER COPIED"))
                        .size(16.0)
                        .strong(),
                );
            });
            ui.add_space(16.0);
            egui::Frame::group(ui.style()).inner_margin(14.0).show(ui, |ui| {
                ui.label(RichText::new(tr!(START_WARNING, START_WARNING_EN)).size(14.5));
            });
            ui.add_space(16.0);
            ui.checkbox(
                &mut self.agree,
                RichText::new(tr!("Rozumím. Zkopírované objekty použiji jen pro osobní potřebu a nebudu je šířit.", "I understand. I will use the copied objects for personal use only and will not distribute them.")).size(14.0),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(self.agree, egui::Button::new(RichText::new(tr!("Pokračovat", "Continue")).size(15.0))).clicked() {
                    self.accepted = true;
                }
                if ui.button(RichText::new(tr!("Ukončit", "Quit")).size(15.0)).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }

    fn main_ui(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("banner").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr!("⚠ Zkopírované objekty jen pro osobní potřebu – DLC se nikdy nekopíruje.", "⚠ Copied objects are for personal use only – DLC is never copied."))
                        .color(Color32::from_rgb(220, 60, 40))
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    language_button(ui);
                    if ui.button(tr!("📜 Co je nového", "📜 What's new")).on_hover_text(tr!("Update log – změny ve všech verzích", "Update log – changes in all versions")).clicked() {
                        self.show_log = !self.show_log;
                    }
                    if ui
                        .button(tr!("⚙ Nastavení", "⚙ Settings"))
                        .on_hover_text(tr!("Placený obsah (DLC), vynechaní tvůrci a složky, potvrzený freeware", "Paid content (DLC), excluded creators and folders, confirmed freeware"))
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                    }
                });
            });
            if self.settings.tampered {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(230, 150, 40),
                        tr!("⚠ Soubor s nastavením (nastaveni.dat) byl upraven mimo aplikaci, proto se nepoužil. \
                         Zabudované DLC platí dál.", "⚠ The settings file (nastaveni.dat) was changed outside the app, so it wasn't used. The built-in DLC list still applies."),
                    );
                    if ui.small_button(tr!("Začít s čistým nastavením", "Start with clean settings")).clicked() {
                        self.settings.reset();
                    }
                });
            }
            if let Some(u) = self.update.clone() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(trf!(
                            "⬆ Je dostupná nová verze {} (máte {}).", "⬆ A new version {} is available (you have {}).",
                            u.version,
                            update::current()
                        ))
                        .color(Color32::from_rgb(70, 140, 230))
                        .strong(),
                    );
                    if ui.add_enabled(!self.busy, egui::Button::new(tr!("Aktualizovat", "Update"))).clicked() {
                        self.start_update(ctx);
                    }
                    if ui.add_enabled(!self.busy, egui::Button::new(tr!("Později", "Later"))).clicked() {
                        self.update = None;
                    }
                });
            }
            ui.add_space(4.0);
        });

        self.changelog_window(ctx);
        self.settings_window(ctx);
        self.zip_window(ctx);
        self.usage_window_ui(ctx);
        self.undo_window(ctx);

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.add_space(6.0);
            if self.busy {
                ui.add(egui::ProgressBar::new(self.progress.1).text(&self.progress.0));
            }
            if let Some(e) = &self.error {
                ui.colored_label(Color32::from_rgb(220, 60, 40), e);
            }
            if let Some(m) = &self.notice {
                ui.colored_label(Color32::from_rgb(70, 140, 230), m);
            }
            if let Some(batch) = &self.last_batch {
                let ok = batch.iter().filter(|(_, r)| r.is_ok()).count();
                ui.colored_label(
                    Color32::from_rgb(60, 170, 80),
                    trf!("Hotovo: {ok} z {} tratí vyexportováno do {}", "Done: {ok} of {} routes exported to {}", batch.len(), self.out_dir),
                );
                egui::ScrollArea::vertical().id_salt("batch").max_height(90.0).show(ui, |ui| {
                    for (name, r) in batch {
                        match r {
                            Ok(x) => ui.label(trf!("✔ {name}: {} souborů ({})", "✔ {name}: {} files ({})", x.files, fmt_size(x.bytes))),
                            Err(e) => ui.colored_label(Color32::from_rgb(220, 60, 40), format!("✖ {name}: {e}")),
                        };
                    }
                });
                if ui.button(tr!("Otevřít výstupní složku", "Open output folder")).clicked() {
                    let _ = std::process::Command::new("explorer").arg(&self.out_dir).spawn();
                }
            }
            if let Some(x) = self.last_export.clone() {
                ui.colored_label(
                    Color32::from_rgb(60, 170, 80),
                    trf!("Hotovo: {} souborů ({}) → {}", "Done: {} files ({}) → {}", x.files, fmt_size(x.bytes), x.zip.display()),
                );
                ui.horizontal(|ui| {
                    if ui.button(tr!("Otevřít výstupní složku", "Open output folder")).clicked() {
                        let _ = std::process::Command::new("explorer").arg(&self.out_dir).spawn();
                    }
                    if !x.folder_deleted && ui.button(tr!("Otevřít README", "Open README")).clicked() {
                        let _ = std::process::Command::new("explorer").arg(&x.folder).spawn();
                    }
                });
            }
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            // Při malém okně se obsah posouvá místo oříznutí.
            let panel_h = ui.available_height();
            egui::ScrollArea::both().id_salt("main").auto_shrink([false, false]).show(ui, |ui| {
                self.main_content(ctx, ui, panel_h);
            });
        });
    }

    /// Okno „Co je nového“: všechny verze, nejnovější nahoře, aktuální zvýrazněná.
    fn changelog_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_log;
        egui::Window::new(tr!("Co je nového – update log", "What's new – update log"))
            .open(&mut open)
            .collapsible(false)
            .default_size([560.0, 460.0])
            .min_width(380.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let current = update::current();
                    for r in changelog::RELEASES {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(trf!("Verze {}", "Version {}", r.version)).strong().size(15.0));
                            ui.label(RichText::new(r.date).weak());
                            if r.version == current {
                                ui.label(RichText::new(tr!("• tuto máte", "• you have this one")).color(Color32::from_rgb(60, 170, 80)));
                            }
                        });
                        for c in if i18n::en() { r.changes_en } else { r.changes } {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("•");
                                ui.label(*c);
                            });
                        }
                        ui.add_space(10.0);
                    }
                });
            });
        self.show_log = open;
    }

    /// Okno „Nastavení“: vlastní DLC, vynechaní tvůrci (s výjimkami), vynechané složky,
    /// potvrzený freeware. Ukládá se zašifrovaně do nastaveni.dat.
    fn settings_window(&mut self, ctx: &egui::Context) {
        if self.show_settings {
            self.ensure_asset_names();
        }
        let red = Color32::from_rgb(220, 60, 40);
        let mut open = self.show_settings;
        let (mut dlc_changed, mut other_changed) = (false, false);
        egui::Window::new(tr!("Nastavení", "Settings"))
            .open(&mut open)
            .collapsible(false)
            .default_size([620.0, 540.0])
            .min_width(440.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // --- DLC ---
                    ui.label(RichText::new(tr!("Placený obsah (DLC) – nikdy se nekopíruje", "Paid content (DLC) – never copied")).strong().size(15.0));
                    ui.label(
                        RichText::new(trf!("Vždy blokováno (nejde vypnout): {}.", "Always blocked (can't be turned off): {}.", dlc::BUILTIN.join(", "))).weak(),
                    );
                    ui.horizontal_top(|ui| {
                        let enter = autocomplete_field(
                            ui,
                            "dlc_add",
                            &mut self.new_dlc,
                            tr!("Tvůrce nebo Tvůrce\\Složka", "Creator or Creator\\Folder"),
                            &self.asset_names,
                        );
                        if ui.button(tr!("Přidat do DLC", "Add to DLC")).clicked() || enter {
                            match self.settings.add_dlc(&self.new_dlc) {
                                Ok(()) => {
                                    self.new_dlc.clear();
                                    self.new_dlc_err = None;
                                    dlc_changed = true;
                                }
                                Err(e) => self.new_dlc_err = Some(e),
                            }
                        }
                    });
                    if let Some(e) = &self.new_dlc_err {
                        ui.colored_label(red, e);
                    }
                    let mut remove = None;
                    if self.settings.dlc.is_empty() {
                        ui.weak(tr!("Zatím jste nic nepřidali.", "You haven't added anything yet."));
                    }
                    for d in &self.settings.dlc {
                        ui.horizontal(|ui| {
                            if ui.small_button("✖").on_hover_text(tr!("Odebrat ze seznamu DLC", "Remove from the DLC list")).clicked() {
                                remove = Some(d.clone());
                            }
                            ui.label(d);
                        });
                    }
                    if let Some(d) = remove {
                        self.settings.remove_dlc(&d);
                        dlc_changed = true;
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    // --- vynechaní tvůrci a složky ---
                    ui.label(RichText::new(tr!("Nekopírovat (vynechané)", "Don't copy (excluded)")).strong().size(15.0));
                    ui.label(
                        RichText::new(
                            tr!("Celého tvůrce vynecháte i v tabulce pravým tlačítkem na název složky. \
                             Složky, které od něj přesto chcete, pak v tabulce zaškrtněte – budou tu jako výjimky.", "You can also exclude a whole creator in the table by right-clicking the folder name. Folders you still want from them you then tick in the table – they show up here as exceptions."),
                        )
                        .weak(),
                    );
                    ui.horizontal_top(|ui| {
                        let enter = autocomplete_field(
                            ui,
                            "excl_add",
                            &mut self.new_excl,
                            tr!("Tvůrce nebo Tvůrce\\Složka", "Creator or Creator\\Folder"),
                            &self.asset_names,
                        );
                        if ui.button(tr!("Vynechat", "Exclude")).clicked() || enter {
                            match self.settings.add_exclusion(&self.new_excl) {
                                Ok(()) => {
                                    self.new_excl.clear();
                                    self.new_excl_err = None;
                                    other_changed = true;
                                }
                                Err(e) => self.new_excl_err = Some(e),
                            }
                        }
                    });
                    if let Some(e) = &self.new_excl_err {
                        ui.colored_label(red, e);
                    }
                    enum Act {
                        Creator(String),
                        Exception(String),
                        Folder(String),
                        Freeware(String),
                    }
                    let mut act = None;
                    if self.settings.excluded_creators.is_empty() && self.settings.excluded_folders.is_empty() {
                        ui.weak(tr!("Nic není vynechané.", "Nothing is excluded."));
                    }
                    for c in &self.settings.excluded_creators {
                        ui.horizontal(|ui| {
                            if ui.small_button("✖").on_hover_text(tr!("Zase kopírovat celého tvůrce", "Copy the whole creator again")).clicked() {
                                act = Some(Act::Creator(c.clone()));
                            }
                            ui.label(trf!("{}   (celý tvůrce)", "{}   (whole creator)", self.pretty(c)));
                        });
                        let prefix = format!("{c}\\");
                        for a in self.settings.allowed.iter().filter(|a| a.starts_with(&prefix)) {
                            ui.horizontal(|ui| {
                                ui.add_space(28.0);
                                if ui.small_button("✖").on_hover_text(tr!("Zrušit výjimku – složka se nebude kopírovat", "Remove the exception – the folder won't be copied")).clicked() {
                                    act = Some(Act::Exception(a.clone()));
                                }
                                ui.label(
                                    RichText::new(trf!("✔ výjimka: {}", "✔ exception: {}", self.pretty(a)))
                                        .color(Color32::from_rgb(60, 170, 80)),
                                );
                            });
                        }
                    }
                    for f in &self.settings.excluded_folders {
                        ui.horizontal(|ui| {
                            if ui.small_button("✖").on_hover_text(tr!("Zase kopírovat tuto složku", "Copy this folder again")).clicked() {
                                act = Some(Act::Folder(f.clone()));
                            }
                            ui.label(self.pretty(f));
                        });
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    // --- freeware ---
                    ui.label(RichText::new(tr!("Potvrzený freeware (složky s archivy .ap)", "Confirmed freeware (folders with .ap archives)")).strong().size(15.0));
                    if self.settings.freeware.is_empty() {
                        ui.weak(tr!("Žádná složka s .ap zatím není potvrzená. Potvrzuje se v tabulce u složky.", "No folder with .ap is confirmed yet. You confirm it in the table next to the folder."));
                    }
                    for f in &self.settings.freeware {
                        ui.horizontal(|ui| {
                            if ui.small_button("✖").on_hover_text(tr!("Zrušit potvrzení – složka se zase bude brát jako možné DLC", "Remove the confirmation – the folder will be treated as possible DLC again")).clicked() {
                                act = Some(Act::Freeware(f.clone()));
                            }
                            ui.label(self.pretty(f));
                        });
                    }
                    if let Some(a) = act {
                        match a {
                            Act::Creator(c) => self.settings.set_creator_copy(&c, true),
                            Act::Exception(f) => self.settings.remove_exception(&f),
                            Act::Folder(f) => self.settings.include_folder(&f),
                            Act::Freeware(f) => self.settings.remove_freeware(&f),
                        }
                        other_changed = true;
                    }
                });
            });
        self.show_settings = open;
        if dlc_changed {
            self.rules = self.settings.rules();
            if self.analysis.take().is_some() {
                self.last_export = None;
                self.notice = Some(tr!("Seznam DLC se změnil – spusťte analýzu znovu.", "The DLC list changed – run the analysis again.").into());
            }
        } else if other_changed {
            if let Some(a) = &mut self.analysis {
                let wl = self.settings.freeware_list();
                for p in &mut a.products {
                    p.excluded = self.settings.is_excluded(&p.provider, &p.product);
                    p.confirmed_free = wl.contains(&p.provider, &p.product);
                }
                a.sort();
            }
            self.last_export = None;
        }
    }

    fn main_content(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, panel_h: f32) {
        {
            ui.horizontal(|ui| {
                ui.heading("ExportRW");
                ui.label(RichText::new(tr!("export objektů z trati pro Train Simulator Classic", "route object export for Train Simulator Classic")).weak());
                ui.label(RichText::new(trf!("verze {}  ·  GNU GPL v3", "version {}  ·  GNU GPL v3", update::current())).weak()).on_hover_text(
                    tr!("Svobodný software pod licencí GNU GPL verze 3 – smíte ho používat, upravovat a šířit \
                     podle jejích podmínek. Je poskytován BEZ JAKÉKOLI ZÁRUKY.\n\
                     Zdrojový kód a plné znění licence: github.com/MrGugucz/ExportRW\n\n\
                     Licence se týká jen tohoto programu, ne objektů, které jím kopírujete – ty patří \
                     jejich autorům.", "Free software under the GNU GPL version 3 – you may use, modify and distribute it under its terms. It comes WITHOUT ANY WARRANTY.\nSource code and full licence text: github.com/MrGugucz/ExportRW\n\nThe licence covers only this program, not the objects you copy with it – those belong to their authors."),
                );
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(!self.busy, |ui| {
                egui::Grid::new("setup").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(tr!("Složka RailWorks:", "RailWorks folder:"));
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.rw_path).desired_width(420.0));
                        if r.lost_focus() {
                            self.load_routes();
                        }
                        if ui.button(tr!("Procházet…", "Browse…")).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.rw_path = p.display().to_string();
                                self.load_routes();
                            }
                        }
                        if ui.button(tr!("Načíst tratě", "Load routes")).clicked() {
                            self.load_routes();
                        }
                    });
                    ui.end_row();

                    ui.label(if self.multi { tr!("Tratě:", "Routes:") } else { tr!("Trať:", "Route:") });
                    let label_of = |r: &RouteInfo| {
                        let mut label = format!("{}   ({})", r.name, r.guid);
                        if r.official {
                            label.push_str(tr!("   [oficiální/DLC]", "   [official/DLC]"));
                        }
                        label
                    };
                    let before = (self.sel, self.multi, self.multi_sel.clone());
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if !self.multi {
                                let text = self
                                    .sel
                                    .map(|i| format!("{}   ({})", self.routes[i].name, self.routes[i].guid))
                                    .unwrap_or_else(|| tr!("– žádná –", "– none –").into());
                                egui::ComboBox::from_id_salt("route").width(520.0).selected_text(text).show_ui(
                                    ui,
                                    |ui| {
                                        for (i, r) in self.routes.iter().enumerate() {
                                            ui.selectable_value(&mut self.sel, Some(i), label_of(r));
                                        }
                                    },
                                );
                            }
                            ui.checkbox(&mut self.multi, tr!("více tratí najednou", "several routes at once"));
                        });
                        if self.multi {
                            ui.horizontal(|ui| {
                                ui.label(tr!("Hledat:", "Search:"));
                                ui.add(egui::TextEdit::singleline(&mut self.route_filter).desired_width(220.0));
                                let f = self.route_filter.to_lowercase();
                                let visible: Vec<usize> = (0..self.routes.len())
                                    .filter(|&i| f.is_empty() || label_of(&self.routes[i]).to_lowercase().contains(&f))
                                    .collect();
                                if ui.button(tr!("Vybrat zobrazené", "Select shown")).clicked() {
                                    self.multi_sel.extend(visible.iter().copied());
                                }
                                if ui.button(tr!("Zrušit výběr", "Clear selection")).clicked() {
                                    self.multi_sel.clear();
                                }
                                ui.label(trf!("vybráno: {}", "selected: {}", self.multi_sel.len()));
                            });
                            egui::ScrollArea::vertical().id_salt("routes_multi").max_height(140.0).show(ui, |ui| {
                                let f = self.route_filter.to_lowercase();
                                for (i, r) in self.routes.iter().enumerate() {
                                    let label = label_of(r);
                                    if !f.is_empty() && !label.to_lowercase().contains(&f) {
                                        continue;
                                    }
                                    let mut on = self.multi_sel.contains(&i);
                                    if ui.checkbox(&mut on, label).changed() {
                                        if on {
                                            self.multi_sel.insert(i);
                                        } else {
                                            self.multi_sel.remove(&i);
                                        }
                                    }
                                }
                            });
                        }
                    });
                    if before != (self.sel, self.multi, self.multi_sel.clone()) {
                        self.analysis = None;
                        self.last_export = None;
                        self.last_batch = None;
                        self.list_saved = None;
                        if before.0 != self.sel {
                            self.load_scenarios();
                        }
                    }
                    ui.end_row();

                    ui.label(tr!("Co analyzovat:", "What to analyse:"));
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.scen_mode, false, tr!("celou trať (objekty + vozidla)", "the whole route (objects + rolling stock)"));
                        ui.radio_value(&mut self.scen_mode, true, tr!("jen scénáře (lokomotivy a vozy)", "scenarios only (locomotives and wagons)"));
                    });
                    ui.end_row();

                    ui.label("");
                    if self.scen_mode && self.multi {
                        ui.label(tr!("všechny scénáře vybraných tratí", "all scenarios of the selected routes"));
                    } else if self.scen_mode {
                        ui.horizontal(|ui| {
                            ui.label(tr!("Scénář:", "Scenario:"));
                            let text = match self.scen_sel.and_then(|i| self.scenarios.get(i)) {
                                Some((_, n)) => n.clone(),
                                None => trf!("všechny scénáře ({})", "all scenarios ({})", self.scenarios.len()),
                            };
                            egui::ComboBox::from_id_salt("scen").width(460.0).selected_text(text).show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.scen_sel,
                                    None,
                                    trf!("všechny scénáře ({})", "all scenarios ({})", self.scenarios.len()),
                                );
                                for (i, (_, n)) in self.scenarios.iter().enumerate() {
                                    ui.selectable_value(&mut self.scen_sel, Some(i), n);
                                }
                            });
                        });
                    } else {
                        ui.checkbox(&mut self.include_scenarios, tr!("Započítat i vozidla ze scénářů", "Include rolling stock from scenarios"));
                    }
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let label = match (self.multi, self.scen_mode) {
                        (true, true) => trf!("🔍 Analyzovat scénáře {} tratí", "🔍 Analyse scenarios of {} routes", self.multi_sel.len()),
                        (true, false) => trf!("🔍 Analyzovat {} tratí", "🔍 Analyse {} routes", self.multi_sel.len()),
                        (false, true) => tr!("🔍 Analyzovat scénáře", "🔍 Analyse scenarios").into(),
                        (false, false) => tr!("🔍 Analyzovat trať", "🔍 Analyse route").into(),
                    };
                    let can = if self.multi { !self.multi_sel.is_empty() } else { self.sel.is_some() };
                    if ui.add_enabled(can, egui::Button::new(RichText::new(label).size(15.0))).clicked() {
                        self.start_analysis(ctx);
                    }
                    ui.add_space(20.0);
                    if ui
                        .button(RichText::new(tr!("📥 Načíst seznamy z jiného PC…", "📥 Load lists from another PC…")).size(15.0))
                        .on_hover_text(
                            tr!("Načte jeden nebo více seznamů chybějících objektů (v dialogu lze vybrat \
                             víc souborů najednou) a vyexportuje jen ty objekty, které má tento PC (bez DLC). \
                             Objekty společné více seznamům se zkopírují jen jednou.", "Loads one or more lists of missing objects (you can select several files in the dialog) and exports only the objects this PC has (no DLC). Objects shared by several lists are copied only once."),
                        )
                        .clicked()
                    {
                        self.start_import(ctx, None);
                    }
                    ui.add_space(20.0);
                    if ui
                        .button(RichText::new(tr!("📂 Všechny složky v Assets", "📂 All folders in Assets")).size(15.0))
                        .on_hover_text(
                            tr!("Načte všechny objekty, které máte v RailWorks, bez ohledu na trať. Hodí se k \
                             nastavení, co se nemá kopírovat: vynechání celých tvůrců (pravým tlačítkem na \
                             složku), výjimky a potvrzení freewaru.", "Loads all objects you have in RailWorks, regardless of route. Useful for setting what not to copy: excluding whole creators (right-click a folder), exceptions and confirming freeware."),
                        )
                        .clicked()
                    {
                        self.start_overview(ctx);
                    }
                    ui.add_space(20.0);
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(RichText::new(tr!("📦 Nahrát ZIP do RailWorks…", "📦 Install ZIP into RailWorks…")).size(15.0)))
                        .on_hover_text(
                            tr!("Nahraje objekty od kamaráda (ZIP z tohoto programu) do vašeho RailWorks. Nejdřív \
                             ukáže, co je nové a co už máte. Nic, co už máte, se bez vašeho souhlasu nepřepíše; \
                             přepsané soubory se zálohují a nahrání jde vrátit. ZIP nebo seznam .json můžete \
                             do okna i přetáhnout myší.", "Installs objects from a friend (a ZIP made by this program) into your RailWorks. It first shows what is new and what you already have. Nothing you already have is replaced without your consent; replaced files are backed up and the install can be undone. You can also drag a ZIP or a .json list into the window."),
                        )
                        .clicked()
                    {
                        self.start_zip(ctx, None);
                    }
                    if let Some((_, desc)) = &self.last_import {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new(RichText::new("↶").size(15.0)))
                            .on_hover_text(trf!("Vrátit poslední nahrání ZIPu ({desc})", "Undo the last ZIP install ({desc})"))
                            .clicked()
                        {
                            self.confirm_undo = true;
                        }
                    }
                });
            });

            let mut toggles: Vec<(usize, bool)> = Vec::new();
            let mut excl_toggles: Vec<(usize, bool)> = Vec::new();
            // (tvůrce, kopírovat) – vynechání / povolení celého tvůrce
            let mut creator_toggles: Vec<(String, bool)> = Vec::new();
            let mut expand_toggles: Vec<String> = Vec::new();
            // „Na kterých tratích se používá“ pro (tvůrce, složka)
            let mut usage_req: Option<(String, String)> = None;
            let mut measured_below: Option<f32> = None;
            let (mut do_copy_text, mut do_save_text) = (false, false);
            let mut do_export = false;
            let mut do_save_list = false;
            if let Some(a) = &self.analysis {
                ui.separator();
                if let Some(src) = &a.from_list {
                    ui.label(
                        RichText::new(trf!(
                            "📥 Doplnění podle seznamu z jiného PC: trať „{}“, {} objektů, seznam vytvořen {}.", "📥 Top-up from another PC's list: route “{}”, {} objects, list created {}.",
                            a.route.name, src.objects, src.created
                        ))
                        .color(Color32::from_rgb(70, 140, 230))
                        .strong(),
                    );
                } else if a.overview {
                    ui.label(
                        RichText::new(
                            tr!("📂 Všechny složky v Assets – tady jen nastavíte, co se má kopírovat. Zaškrtávátko \
                             vlevo = kopírovat složku, pravé tlačítko na název = vynechat celého tvůrce.", "📂 All folders in Assets – here you only set what gets copied. Checkbox on the left = copy the folder, right-click the name = exclude the whole creator."),
                        )
                        .color(Color32::from_rgb(70, 140, 230))
                        .strong(),
                    );
                } else if a.scope.scenarios_only() {
                    ui.label(RichText::new(trf!("Rozsah: {}", "Scope: {}", a.scope.describe())).strong());
                }
                let count = |st: Status| a.products.iter().filter(|p| p.status() == st).count();
                let copy_bytes: u64 =
                    a.products.iter().filter(|p| p.status() == Status::Copy).map(|p| p.export_size(self.only_needed).1).sum();
                if a.overview {
                    ui.label(trf!(
                        "Složek v Assets: {}.  Kopírovalo by se: {}.  Vynecháno vámi: {}.  DLC: {}.  Podezření na DLC: {}.", "Folders in Assets: {}.  Would be copied: {}.  Excluded by you: {}.  DLC: {}.  Suspected DLC: {}.",
                        a.products.len(),
                        count(Status::Copy),
                        count(Status::Excluded),
                        count(Status::KnownDlc),
                        count(Status::SuspectedDlc)
                    ));
                } else {
                ui.label(trf!(
                    "Přečteno {} souborů trati a {} objektů.  Ke kopírování: {} složek ({}).  Vynecháno vámi: {}.  DLC: {}.  Podezření na DLC: {}.  Chybí: {}.", "Read {} route files and {} objects.  To copy: {} folders ({}).  Excluded by you: {}.  DLC: {}.  Suspected DLC: {}.  Missing: {}.",
                    a.route_files_scanned,
                    a.blueprints_scanned,
                    count(Status::Copy),
                    fmt_size(copy_bytes),
                    count(Status::Excluded),
                    count(Status::KnownDlc),
                    count(Status::SuspectedDlc),
                    count(Status::NotInstalled)
                ));
                }
                let red = Color32::from_rgb(220, 60, 40);
                if self.check_after_import && !a.overview && a.from_list.is_none() {
                    let left = still_missing(a);
                    if left == 0 {
                        ui.colored_label(
                            Color32::from_rgb(60, 170, 80),
                            RichText::new(tr!("✔ Po nahrání ZIPu trati nic nechybí.", "✔ After installing the ZIP, nothing is missing from the route.")).strong(),
                        );
                    } else {
                        ui.colored_label(
                            Color32::from_rgb(230, 150, 40),
                            RichText::new(trf!(
                                "⚠ Po nahrání ZIPu trati pořád chybí {left} objektů (ukazuje je filtr „Něco chybí“). \
                                 Můžete z nich uložit nový seznam pro kamaráda.", "⚠ After installing the ZIP, the route is still missing {left} objects (the “Something missing” filter shows them). You can save a new list for your friend from them."
                            ))
                            .strong(),
                        );
                    }
                }
                let dlc_missing: Vec<String> = a
                    .products
                    .iter()
                    .filter(|p| p.status() == Status::KnownDlc && !p.installed())
                    .map(|p| p.rel())
                    .collect();
                if !a.overview && !dlc_missing.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            red,
                            trf!(
                                "✖ Trať potřebuje placený obsah (DLC), který nemáte: {} složek. Ten vám kamarád \
                                 poslat nemůže – je potřeba ho koupit (např. na Steamu).", "✖ The route needs paid content (DLC) you don't own: {} folders. Your friend can't send it – it has to be bought (e.g. on Steam).",
                                dlc_missing.len()
                            ),
                        );
                        if ui.small_button(tr!("Zkopírovat seznam", "Copy list")).clicked() {
                            ui.ctx().copy_text(dlc_missing.join("\n"));
                        }
                    });
                }
                // filtr a hledání v tabulce
                ui.horizontal(|ui| {
                    ui.label(tr!("Hledat:", "Search:"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.table_filter)
                            .hint_text(tr!("složka nebo objekt…", "folder or object…"))
                            .desired_width(200.0),
                    );
                    if !self.table_filter.is_empty() && ui.small_button("✖").on_hover_text(tr!("Smazat hledání", "Clear search")).clicked() {
                        self.table_filter.clear();
                    }
                    ui.add_space(12.0);
                    for v in [View::All, View::Copy, View::Missing, View::Dlc, View::Excluded] {
                        let n = a.products.iter().filter(|p| v.matches(p)).count();
                        ui.selectable_value(&mut self.table_view, v, format!("{} ({n})", v.label()));
                    }
                });
                let q = self.table_filter.trim().to_lowercase();
                let visible: Vec<usize> = a
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| self.table_view.matches(p))
                    .filter(|(_, p)| {
                        q.is_empty()
                            || p.rel().to_lowercase().contains(&q)
                            || p.blueprints.iter().any(|b| b.to_lowercase().contains(&q))
                    })
                    .map(|(i, _)| i)
                    .collect();
                let w = col_widths(ui.available_width() - 16.0);
                // záhlaví mimo posuvnou část – zůstává vždy vidět
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = COL_GAP;
                    let heads = [tr!("Kopírovat", "Copy"), tr!("Stav", "Status"), tr!("Složka", "Folder"), tr!("Objektů", "Objects"), tr!("Velikost", "Size"), tr!("Poznámka", "Note")];
                    for (i, t) in heads.iter().enumerate() {
                        cell(ui, w[i], |ui| {
                            let r = ui.strong(*t);
                            if i == 0 {
                                r.on_hover_text(
                                    tr!("▶ rozbalí seznam objektů složky. Odškrtněte složky, které nechcete \
                                     kopírovat (např. neveřejné objekty) – volba se zapamatuje.", "▶ expands the folder's object list. Untick folders you don't want to copy (e.g. non-public objects) – the choice is remembered."),
                                );
                            }
                        });
                    }
                });
                ui.separator();
                // Výška tabulky: zbytek okna po odečtení ovládání pod ní (při malém okně aspoň 160 px,
                // pak se posouvá celé okno).
                let used = ui.cursor().top() - ui.min_rect().top();
                let h = (panel_h - used - self.below_h - 12.0).max(160.0);
                egui::ScrollArea::vertical()
                    .id_salt("results")
                    .max_height(h)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                    if visible.is_empty() {
                        ui.add_space(8.0);
                        ui.weak(tr!("Žádná složka neodpovídá filtru.", "No folder matches the filter."));
                    }
                    for (row, &i) in visible.iter().enumerate() {
                        let p = &a.products[i];
                        let rk = p.rel().to_lowercase();
                        let open = self.expanded.contains(&rk);
                        let fill = if row % 2 == 1 { ui.visuals().faint_bg_color } else { Color32::TRANSPARENT };
                        egui::Frame::NONE.fill(fill).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = COL_GAP;
                                let expandable = !p.blueprints.is_empty() || !p.used_by.is_empty() || p.listed;
                                cell(ui, w[0], |ui| {
                                    if expandable {
                                        let arrow = if open { "▼" } else { "▶" };
                                        if ui
                                            .add(egui::Button::new(arrow).frame(false))
                                            .on_hover_text(tr!("Podrobnosti: objekty, proč se složka kopíruje, na kterých tratích se používá", "Details: objects, why the folder is copied, which routes use it"))
                                            .clicked()
                                        {
                                            expand_toggles.push(rk.clone());
                                        }
                                    } else {
                                        ui.add_space(18.0);
                                    }
                                    if matches!(p.status(), Status::Copy | Status::Excluded | Status::SuspectedDlc) {
                                        let mut c = !p.excluded;
                                        if ui
                                            .checkbox(&mut c, "")
                                            .on_hover_text(
                                                tr!("Kopírovat tuto složku. Pravým tlačítkem na název složky \
                                                 vynecháte celého tvůrce.", "Copy this folder. Right-click the folder name to exclude the whole creator."),
                                            )
                                            .changed()
                                        {
                                            excl_toggles.push((i, c));
                                        }
                                    }
                                });
                                let (txt, col) = match p.status() {
                                    Status::Copy => (tr!("✔ kopíruje se", "✔ copied"), Color32::from_rgb(60, 170, 80)),
                                    Status::Excluded => (tr!("⊘ vynecháno vámi", "⊘ excluded by you"), Color32::from_rgb(150, 110, 200)),
                                    Status::KnownDlc if !p.installed() => (tr!("✖ DLC – nemáte", "✖ DLC – not owned"), Color32::from_rgb(220, 60, 40)),
                                    Status::KnownDlc => ("✖ DLC", Color32::from_rgb(220, 60, 40)),
                                    Status::SuspectedDlc => (tr!("? asi DLC (.ap)", "? likely DLC (.ap)"), Color32::from_rgb(230, 150, 30)),
                                    Status::NotInstalled => (tr!("– chybí", "– missing"), Color32::GRAY),
                                    Status::Unused => (tr!("○ nepoužito", "○ unused"), Color32::GRAY),
                                };
                                // ⚠ = kopíruje se, ale některé objekty chybí nebo jim chybí textura/model
                                let warn = p.status() == Status::Copy && (!p.missing.is_empty() || !p.incomplete.is_empty());
                                cell(ui, w[1], |ui| {
                                    if warn {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            ui.label(RichText::new(txt).color(col));
                                            let mut tip = Vec::new();
                                            if !p.missing.is_empty() {
                                                tip.push(trf!("{} objektů v této složce na disku chybí", "{} objects of this folder are missing on disk", p.missing.len()));
                                            }
                                            if !p.incomplete.is_empty() {
                                                tip.push(trf!("{} objektům chybí textura nebo model", "{} objects are missing a texture or model", p.incomplete.len()));
                                            }
                                            ui.label(RichText::new("⚠").color(Color32::from_rgb(240, 200, 40)).strong())
                                                .on_hover_text(trf!(
                                                    "{}.\nPodrobnosti po rozkliknutí složky (▶).", "{}.\nDetails when you expand the folder (▶).",
                                                    tip.join(", ")
                                                ));
                                        });
                                    } else {
                                        trunc_label(ui, RichText::new(txt).color(col));
                                    }
                                });
                                cell(ui, w[2], |ui| {
                                    let r = ui.add(egui::Label::new(p.rel()).truncate().sense(egui::Sense::click()));
                                    if r.clicked() && expandable {
                                        expand_toggles.push(rk.clone());
                                    }
                                    let excluded = self.settings.creator_excluded(&p.provider);
                                    let is_dlc = p.known_dlc.is_some();
                                    r.context_menu(|ui| {
                                        let prov = &p.provider;
                                        if !is_dlc {
                                            if !excluded {
                                                if ui.button(trf!("⊘ Vynechat celého tvůrce {prov}", "⊘ Exclude the whole creator {prov}")).clicked() {
                                                    creator_toggles.push((prov.clone(), false));
                                                    ui.close_menu();
                                                }
                                                ui.weak(tr!("Pak můžete zaškrtnout složky, které od něj chcete.", "Then you can tick the folders you want from them."));
                                            } else if ui.button(trf!("✔ Zase kopírovat celého tvůrce {prov}", "✔ Copy the whole creator {prov} again")).clicked() {
                                                creator_toggles.push((prov.clone(), true));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                        }
                                        if ui
                                            .button(tr!("🔎 Na kterých tratích se používá", "🔎 Which routes use it"))
                                            .on_hover_text(tr!("Projde všechny nainstalované tratě i se scénáři", "Goes through all installed routes including scenarios"))
                                            .clicked()
                                        {
                                            usage_req = Some((p.provider.clone(), p.product.clone()));
                                            ui.close_menu();
                                        }
                                    });
                                });
                                cell(ui, w[3], |ui| {
                                    if p.listed {
                                        ui.weak("–");
                                    } else {
                                        ui.label(p.blueprints.len().to_string());
                                    }
                                });
                                cell(ui, w[4], |ui| {
                                    if p.installed() && p.known_dlc.is_none() && (!p.blueprints.is_empty() || p.listed) {
                                        ui.label(fmt_size(p.export_size(self.only_needed).1));
                                    }
                                });
                                cell(ui, w[5], |ui| {
                                    let creator_out = self.settings.creator_excluded(&p.provider);
                                    if p.status() == Status::Unused {
                                        trunc_label(ui, tr!("jen zmíněno, žádný objekt se nepoužívá", "only mentioned, no object is used"));
                                    } else if p.known_dlc.is_none() && p.excluded && creator_out {
                                        // zaškrtnutí vlevo udělá výjimku – potvrzení freewaru se tu neukazuje,
                                        // aby se nepletlo s výjimkou
                                        trunc_label(ui, trf!("vynechán celý tvůrce {} – zaškrtnutím přidáte výjimku", "whole creator {} excluded – tick to add an exception", p.provider));
                                    } else if p.known_dlc.is_none() && p.excluded {
                                        trunc_label(ui, tr!("vynecháno – zaškrtnutím vlevo zase kopírovat", "excluded – tick on the left to copy again"));
                                    } else if p.has_ap && p.known_dlc.is_none() {
                                        let mut c = p.confirmed_free;
                                        let label = if creator_out {
                                            tr!("výjimka – potvrzuji, že to NENÍ DLC", "exception – I confirm this is NOT DLC")
                                        } else {
                                            tr!("potvrzuji, že to NENÍ DLC", "I confirm this is NOT DLC")
                                        };
                                        if ui.checkbox(&mut c, label).changed() {
                                            toggles.push((i, c));
                                        }
                                    } else if let Some(r) = &p.known_dlc {
                                        if p.installed() {
                                            trunc_label(ui, trf!("pravidlo „{r}“", "rule “{r}”"));
                                        } else {
                                            trunc_label(ui, tr!("placený obsah, který nemáte – jde jen koupit", "paid content you don't own – can only be bought"));
                                        }
                                    } else if creator_out {
                                        trunc_label(ui, tr!("výjimka – tvůrce je vynechán", "exception – the creator is excluded"));
                                    } else if !p.direct {
                                        let n = p.used_by.len();
                                        match p.used_by.keys().next() {
                                            Some(who) if n > 1 => trunc_label(ui, trf!("potřebuje ji {who} a další ({})", "needed by {who} and others ({})", n - 1)),
                                            Some(who) => trunc_label(ui, trf!("potřebuje ji {who}", "needed by {who}")),
                                            None => trunc_label(ui, tr!("závislost jiného objektu", "dependency of another object")),
                                        };
                                    } else if !p.missing.is_empty() || !p.incomplete.is_empty() {
                                        let mut parts = Vec::new();
                                        if !p.missing.is_empty() {
                                            parts.push(trf!("chybí {} objektů", "{} objects missing", p.missing.len()));
                                        }
                                        if !p.incomplete.is_empty() {
                                            parts.push(trf!("{} bez textur/modelu", "{} without textures/model", p.incomplete.len()));
                                        }
                                        trunc_label(ui, parts.join(", "));
                                    }
                                });
                            });
                            if open {
                                let usage = self.route_usage.as_ref().map(|u| u.get(&scan::key(&p.provider, &p.product)));
                                ui.indent(("ind", i), |ui| {
                                    if product_detail(ui, p, i, usage) {
                                        usage_req = Some((p.provider.clone(), p.product.clone()));
                                    }
                                });
                            }
                        });
                    }
                });

                let table_end = ui.cursor().top();
                ui.separator();
                if a.overview {
                    ui.label(
                        RichText::new(
                            tr!("Export se dělá z konkrétní trati – nastavení odsud (vynechané složky a tvůrci, \
                             freeware) se při něm použije samo.", "Export is done from a specific route – the settings from here (excluded folders and creators, freeware) are applied automatically."),
                        )
                        .weak(),
                    );
                } else {
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr!("Výstupní složka:", "Output folder:"));
                        ui.add(egui::TextEdit::singleline(&mut self.out_dir).desired_width(420.0));
                        if ui.button(tr!("Procházet…", "Browse…")).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.out_dir = p.display().to_string();
                                save_out_dir(&self.out_dir);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr!("Co kopírovat:", "What to copy:"));
                        ui.radio_value(&mut self.only_needed, true, tr!("jen potřebné soubory použitých objektů (doporučeno)", "only the needed files of used objects (recommended)"));
                        ui.radio_value(&mut self.only_needed, false, tr!("celé složky", "whole folders"));
                    });
                    if a.routes.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label(tr!("Více tratí:", "Several routes:"));
                            ui.radio_value(&mut self.split_export, false, tr!("jeden společný ZIP (objekty se neopakují)", "one shared ZIP (objects aren't repeated)"));
                            ui.radio_value(&mut self.split_export, true, tr!("ZIP pro každou trať zvlášť", "a separate ZIP for each route"));
                        });
                    }
                    ui.horizontal(|ui| {
                        if a.from_list.is_none() {
                            let official = a.routes.iter().all(|r| r.official);
                            let text = match (a.scope.scenarios_only(), a.routes.len() > 1) {
                                (true, _) => tr!("Přiložit i soubory scénářů (Content\\Routes\\…\\Scenarios)", "Include the scenario files too (Content\\Routes\\…\\Scenarios)"),
                                (false, false) => tr!("Přiložit i samotnou trať (Content\\Routes)", "Include the route itself too (Content\\Routes)"),
                                (false, true) => tr!("Přiložit i samotné tratě (Content\\Routes, kromě oficiálních)", "Include the routes themselves too (Content\\Routes, except official ones)"),
                            };
                            ui.add_enabled_ui(!official, |ui| {
                                ui.checkbox(&mut self.include_route, text);
                            });
                            if official {
                                ui.label(tr!("(oficiální/DLC trať se nepřikládá)", "(an official/DLC route is not included)"));
                            }
                        }
                        ui.checkbox(&mut self.delete_folder, tr!("Po zabalení smazat nezabalenou složku", "Delete the unpacked folder after zipping"));
                    });
                    ui.horizontal(|ui| {
                        let can = count(Status::Copy) > 0 && !self.out_dir.trim().is_empty();
                        if ui
                            .add_enabled(can, egui::Button::new(RichText::new(tr!("📦 Exportovat a zabalit do ZIP", "📦 Export and pack into ZIP")).size(15.0)))
                            .clicked()
                        {
                            do_export = true;
                        }
                        let missing = list::MissingList::count(a);
                        if a.from_list.is_none() {
                            ui.add_space(20.0);
                            if ui
                                .add_enabled(
                                    missing > 0,
                                    egui::Button::new(
                                        RichText::new(trf!("💾 Uložit seznam chybějících ({missing})…", "💾 Save missing list ({missing})…")).size(15.0),
                                    ),
                                )
                                .on_hover_text(
                                    tr!("Uloží seznam objektů, které na tomto PC chybí. Na jiném PC ho načtěte \
                                     tlačítkem „Načíst seznam z jiného PC“ a vyexportuje se jen to, co chybí.", "Saves the list of objects missing on this PC. Load it on another PC with “Load lists from another PC” and only what's missing gets exported."),
                                )
                                .clicked()
                            {
                                do_save_list = true;
                            }
                        }
                        ui.add_space(8.0);
                        if ui
                            .add_enabled(missing > 0, egui::Button::new(RichText::new(tr!("📋 Do schránky", "📋 To clipboard")).size(15.0)))
                            .on_hover_text(
                                tr!("Zkopíruje čitelný seznam chybějících objektů – třeba pro dotaz na Discordu, \
                                 kde je sehnat. Zkrátí se na 2000 znaků, aby se vešel do jedné zprávy.", "Copies a readable list of missing objects – e.g. to ask on Discord where to get them. It's shortened to 2000 characters to fit in one message."),
                            )
                            .clicked()
                        {
                            do_copy_text = true;
                        }
                        if ui
                            .add_enabled(missing > 0, egui::Button::new(RichText::new("📄 TXT…").size(15.0)))
                            .on_hover_text(tr!("Uloží celý seznam chybějících objektů jako textový soubor.", "Saves the whole list of missing objects as a text file."))
                            .clicked()
                        {
                            do_save_text = true;
                        }
                    });
                    if let Some(m) = &self.list_saved {
                        ui.colored_label(Color32::from_rgb(60, 170, 80), m);
                    }
                    if let Some(m) = &self.text_msg {
                        ui.colored_label(Color32::from_rgb(60, 170, 80), m);
                    }
                });
                }
                measured_below = Some(ui.cursor().top() - table_end);
            }
            // výška ovládání pod tabulkou – podle ní se v dalším snímku spočítá výška tabulky
            if let Some(b) = measured_below {
                if (b - self.below_h).abs() > 0.5 {
                    self.below_h = b;
                    ctx.request_repaint();
                }
            }
            if do_export {
                self.start_export(ctx);
            }
            if do_save_list {
                self.save_list();
            }
            if do_copy_text || do_save_text {
                if let Some(a) = &self.analysis {
                    let l = list::MissingList::from_analysis(a);
                    if do_copy_text {
                        let t = l.to_text(Some(DISCORD_LIMIT));
                        let n = t.chars().count();
                        ctx.copy_text(t);
                        self.text_msg = Some(trf!("Seznam chybějících je ve schránce ({n} znaků) – vložte ho Ctrl+V.", "The missing list is in the clipboard ({n} characters) – paste it with Ctrl+V."));
                    } else if let Some(p) = rfd::FileDialog::new()
                        .set_file_name(format!("chybejici_{}.txt", export::sanitize(&l.route_name)))
                        .add_filter("Text", &["txt"])
                        .save_file()
                    {
                        let mut bytes = vec![0xEF, 0xBB, 0xBF];
                        bytes.extend_from_slice(l.to_text(None).replace('\n', "\r\n").as_bytes());
                        self.text_msg = Some(match std::fs::write(&p, bytes) {
                            Ok(()) => trf!("Seznam uložen: {}", "List saved: {}", p.display()),
                            Err(e) => trf!("Uložení selhalo: {e}", "Saving failed: {e}"),
                        });
                    }
                }
            }
            if !excl_toggles.is_empty() {
                // bez přeřazení – řádek zůstane na místě, ať se dá kliknout zpět
                if let Some(a) = &mut self.analysis {
                    for (i, copy) in excl_toggles {
                        let p = &a.products[i];
                        self.settings.set_folder_copy(&p.provider, &p.product, copy);
                    }
                    for p in &mut a.products {
                        p.excluded = self.settings.is_excluded(&p.provider, &p.product);
                    }
                }
                self.last_export = None;
            }
            if !creator_toggles.is_empty() {
                for (prov, copy) in creator_toggles {
                    self.settings.set_creator_copy(&prov, copy);
                }
                if let Some(a) = &mut self.analysis {
                    for p in &mut a.products {
                        p.excluded = self.settings.is_excluded(&p.provider, &p.product);
                    }
                }
                self.last_export = None;
            }
            if !toggles.is_empty() {
                if let Some(a) = &mut self.analysis {
                    for (i, on) in toggles {
                        let p = &mut a.products[i];
                        p.confirmed_free = on;
                        self.settings.set_freeware(&p.provider, &p.product, on);
                    }
                    a.sort();
                }
                self.last_export = None;
            }
            for k in expand_toggles {
                if !self.expanded.remove(&k) {
                    self.expanded.insert(k);
                }
            }
            if let Some(x) = usage_req {
                self.usage_window = Some(x);
                if self.route_usage.is_none() {
                    self.start_route_usage(ctx);
                }
            }
        }
    }
}

/// Soubor vedle programu s naposledy použitou výstupní složkou.
const OUT_DIR_FILE: &str = "vystupni_slozka.txt";

fn load_out_dir() -> Option<String> {
    let s = std::fs::read_to_string(dlc::config_dir().join(OUT_DIR_FILE)).ok()?;
    let s = s.trim().trim_start_matches('\u{feff}').trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn save_out_dir(dir: &str) {
    let dir = dir.trim();
    if !dir.is_empty() && load_out_dir().as_deref() != Some(dir) {
        let _ = std::fs::write(dlc::config_dir().join(OUT_DIR_FILE), dir);
    }
}

/// Discord bere do jedné zprávy nejvýš 2000 znaků.
const DISCORD_LIMIT: usize = 2000;

/// Filtr tabulky výsledků.
#[derive(Clone, Copy, PartialEq)]
enum View {
    All,
    Copy,
    Missing,
    Dlc,
    Excluded,
}

impl View {
    fn label(self) -> &'static str {
        match self {
            View::All => tr!("Vše", "All"),
            View::Copy => tr!("Kopíruje se", "Copied"),
            View::Missing => tr!("Něco chybí", "Something missing"),
            View::Dlc => "DLC",
            View::Excluded => tr!("Vynecháno", "Excluded"),
        }
    }

    fn matches(self, p: &scan::ProductEntry) -> bool {
        let st = p.status();
        match self {
            View::All => true,
            View::Copy => st == Status::Copy,
            View::Missing => {
                st == Status::NotInstalled
                    || (st == Status::KnownDlc && !p.installed())
                    || ((!p.missing.is_empty() || !p.incomplete.is_empty())
                        && matches!(st, Status::Copy | Status::Excluded | Status::SuspectedDlc))
            }
            View::Dlc => matches!(st, Status::KnownDlc | Status::SuspectedDlc),
            View::Excluded => st == Status::Excluded,
        }
    }
}

/// Textové pole s našeptávačem názvů z Assets. Píše se kus názvu (např. „kal“), pod polem
/// se ukážou shody; šipkami se vybírá, Tab nebo Enter (s vybraným návrhem) nebo kliknutí
/// návrh doplní. Vrací true, když uživatel zadání potvrdil Enterem (bez vybraného návrhu).
fn autocomplete_field(ui: &mut egui::Ui, id: &str, text: &mut String, hint: &str, cands: &[String]) -> bool {
    use egui::{Key, Modifiers};
    let id = ui.make_persistent_id(id);
    let te_id = id.with("text");
    let rect_id = id.with("rect");
    let focused = ui.memory(|m| m.has_focus(te_id));
    // seznam zůstane i při najetí myší (kliknutí na návrh pole na chvíli odebere fokus)
    let last_rect: Option<egui::Rect> = ui.data(|d| d.get_temp(rect_id));
    let over_list = last_rect.is_some_and(|r| ui.rect_contains_pointer(r));
    let matches = suggest(text, cands);
    let show = (focused || over_list) && !matches.is_empty();
    let mut sel: Option<usize> = ui.data(|d| d.get_temp(id)).unwrap_or(None).filter(|s: &usize| *s < matches.len());
    let mut accept: Option<String> = None;
    if focused && show {
        let (down, up, tab) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });
        if down {
            sel = Some(sel.map_or(0, |s| (s + 1).min(matches.len() - 1)));
        }
        if up {
            sel = sel.and_then(|s| s.checked_sub(1));
        }
        if tab {
            accept = Some(matches[sel.unwrap_or(0)].clone());
        }
        if let Some(s) = sel {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                accept = Some(matches[s].clone());
            }
        }
    }
    let mut submit = false;
    ui.vertical(|ui| {
        let r = ui.add(egui::TextEdit::singleline(text).id(te_id).hint_text(hint).desired_width(300.0));
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && accept.is_none() {
            submit = true;
        }
        if show && accept.is_none() {
            let fr = egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(300.0);
                for (i, m) in matches.iter().enumerate() {
                    if ui.selectable_label(sel == Some(i), m.as_str()).clicked() {
                        accept = Some(m.clone());
                    }
                }
                ui.weak(tr!("↑↓ vybrat · Tab / Enter doplnit", "↑↓ select · Tab / Enter complete"));
            });
            ui.data_mut(|d| d.insert_temp(rect_id, fr.response.rect));
        } else {
            ui.data_mut(|d| d.remove::<egui::Rect>(rect_id));
        }
    });
    if let Some(a) = accept {
        *text = a;
        sel = None;
        submit = false;
        // fokus zpět do pole a kurzor na konec
        ui.memory_mut(|m| m.request_focus(te_id));
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te_id) {
            let end = egui::text::CCursor::new(text.chars().count());
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            st.store(ui.ctx(), te_id);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, sel));
    submit
}

/// Až 8 návrhů pro našeptávač: nejdřív názvy, které zadáním začínají (celé nebo část za „\“),
/// pak ty, které ho obsahují; kratší dřív. Přesná shoda se nenabízí.
fn suggest(text: &str, cands: &[String]) -> Vec<String> {
    let q = text.trim().replace('/', "\\").to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u8, &String)> = cands
        .iter()
        .filter_map(|c| {
            let l = c.to_lowercase();
            if l == q {
                None
            } else if l.starts_with(&q) {
                Some((0, c))
            } else if l.split('\\').any(|part| part.starts_with(&q)) {
                Some((1, c))
            } else if l.contains(&q) {
                Some((2, c))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    scored.into_iter().take(8).map(|(_, c)| c.clone()).collect()
}

/// Šířky sloupců tabulky výsledků: rozbalit+kopírovat, stav, složka, objektů, velikost, poznámka.
const COL_FIXED: [f32; 5] = [70.0, 130.0, 62.0, 82.0, 230.0];
const COL_GAP: f32 = 8.0;
const FOLDER_MIN: f32 = 200.0;

fn col_widths(avail: f32) -> [f32; 6] {
    let fixed: f32 = COL_FIXED.iter().sum::<f32>() + COL_GAP * 6.0;
    let folder = (avail - fixed).max(FOLDER_MIN);
    [COL_FIXED[0], COL_FIXED[1], folder, COL_FIXED[2], COL_FIXED[3], COL_FIXED[4]]
}

/// Buňka pevné šířky; obsah, který se nevejde, se zkrátí (ne přeteče do vedlejšího sloupce).
fn cell(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(w);
        ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
        add(ui);
    });
}

fn trunc_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).truncate())
}

/// Rozbalený detail složky: které použité objekty v ní jsou a které chybí.
/// Přepínač čeština / angličtina (ukazuje jazyk, na který se přepne).
fn language_button(ui: &mut egui::Ui) {
    if ui
        .button(tr!("🌐 English", "🌐 Čeština"))
        .on_hover_text(tr!("Switch the app to English", "Přepnout aplikaci do češtiny"))
        .clicked()
    {
        i18n::set_en(!i18n::en());
    }
}

/// Kolik objektů trati ještě chybí (bez DLC) – pro kontrolu po nahrání ZIPu.
fn still_missing(a: &Analysis) -> usize {
    a.products
        .iter()
        .map(|p| match p.status() {
            Status::KnownDlc | Status::Unused => 0,
            Status::NotInstalled => p.blueprints.len().max(1),
            _ => p.missing.len() + p.incomplete.len(),
        })
        .sum()
}

/// Podrobnosti složky pod řádkem tabulky. `usage`: None = ještě nezjištěno, Some(None) = žádná
/// trať, Some(Some(tratě)). Vrací true, když uživatel chce zjistit, které tratě ji používají.
fn product_detail(ui: &mut egui::Ui, p: &scan::ProductEntry, id: usize, usage: Option<Option<&Vec<String>>>) -> bool {
    let red = Color32::from_rgb(220, 60, 40);
    let orange = Color32::from_rgb(230, 150, 40);
    let mut want_usage = false;
    egui::Frame::group(ui.style()).inner_margin(8.0).show(ui, |ui| {
        let dlc = p.known_dlc.is_some();
        // když složka v Assets vůbec není, chybí všechno
        let all_missing = !p.installed();
        let missing: HashSet<&str> = p.missing.iter().map(String::as_str).collect();
        let n_missing = if all_missing { p.blueprints.len() } else { missing.len() };
        ui.horizontal_wrapped(|ui| {
            if p.listed {
                ui.label(trf!("Celá složka: {} souborů, {}.", "Whole folder: {} files, {}.", p.files, fmt_size(p.bytes)));
            } else {
                ui.label(trf!("Trať používá {} objektů z této složky.", "The route uses {} objects from this folder.", p.blueprints.len()));
            }
            if dlc && !p.installed() {
                ui.colored_label(red, tr!("Placený obsah (DLC), který nemáte – kamarád ho poslat nemůže, jde jen koupit.", "Paid content (DLC) you don't own – a friend can't send it, it can only be bought."));
            } else if dlc {
                ui.label(tr!("DLC – obsah se nečte ani nekopíruje.", "DLC – the content is neither read nor copied."));
            } else {
                ui.label(trf!("V Assets je: {}.", "In Assets: {}.", p.blueprints.len() - n_missing));
                if n_missing > 0 {
                    ui.colored_label(red, trf!("Chybí: {n_missing}.", "Missing: {n_missing}."));
                }
                if !all_missing && !p.incomplete.is_empty() {
                    ui.colored_label(orange, trf!("Bez textur nebo modelu: {}.", "Without textures or model: {}.", p.incomplete.len()))
                        .on_hover_text(tr!("Objekt v Assets je, ale chybí mu soubor, na který odkazuje. Uloží se do seznamu chybějících, takže ho kamarád pošle celý.", "The object is in Assets, but a file it refers to is missing. It goes into the missing list, so your friend sends it complete."));
                }
                if !p.needed.is_empty() {
                    ui.label(trf!("Souborů ke kopírování: {}.", "Files to copy: {}.", p.needed.len()));
                }
            }
            if let Some(d) = &p.dir {
                if ui.small_button(tr!("Otevřít složku", "Open folder")).clicked() {
                    let _ = std::process::Command::new("explorer").arg(d).spawn();
                }
            }
        });
        // proč se složka kopíruje
        if !p.used_by.is_empty() {
            ui.label(
                RichText::new(if p.direct || p.listed {
                    tr!("Potřebují ji i objekty z jiných složek:", "Objects from other folders need it too:")
                } else {
                    tr!("Trať ji nepoužívá přímo – potřebují ji objekty z jiných složek:", "The route doesn't use it directly – objects from other folders need it:")
                })
                .strong(),
            );
            for (who, bps) in p.used_by.iter().take(8) {
                ui.label(format!("•  {who}:  {}", bps.iter().cloned().collect::<Vec<_>>().join(", ")));
            }
            if p.used_by.len() > 8 {
                ui.weak(trf!("… a další {}", "… and {} more", p.used_by.len() - 8));
            }
        }
        ui.horizontal_wrapped(|ui| match usage {
            Some(Some(v)) => {
                ui.label(trf!("Používají ji tratě (i se scénáři): {}", "Used by routes (including scenarios): {}", v.join(", ")));
            }
            Some(None) => {
                ui.weak(tr!("Žádná nainstalovaná trať ani její scénáře ji nepoužívají.", "No installed route or its scenarios use it."));
            }
            None => {
                if ui
                    .small_button(tr!("🔎 Na kterých tratích se používá?", "🔎 Which routes use it?"))
                    .on_hover_text(tr!("Projde všechny nainstalované tratě i se scénáři – může to trvat pár minut.", "Goes through all installed routes including scenarios – this can take a few minutes."))
                    .clicked()
                {
                    want_usage = true;
                }
            }
        });
        // chybějící nahoře, pak neúplné (0 = chybí, 1 = neúplný, 2 = v pořádku)
        let mut items: Vec<(&str, u8)> = p
            .blueprints
            .iter()
            .map(|b| {
                let s = if all_missing || missing.contains(b.as_str()) {
                    0
                } else if p.incomplete.contains_key(b) {
                    1
                } else {
                    2
                };
                (b.as_str(), s)
            })
            .collect();
        items.sort_by_key(|(b, s)| (*s, *b));
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical().id_salt(("detail", id)).max_height(220.0).auto_shrink([false, true]).show_rows(
            ui,
            row_h,
            items.len(),
            |ui, range| {
                for (b, s) in &items[range] {
                    if dlc {
                        ui.label(format!("•  {b}"));
                    } else if *s == 0 {
                        ui.colored_label(red, trf!("✖  {b}   – v Assets není", "✖  {b}   – not in Assets"));
                    } else if *s == 1 {
                        let refs = &p.incomplete[*b];
                        let mut what = refs.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
                        if refs.len() > 2 {
                            what.push_str(&trf!(" a další {}", " and {} more", refs.len() - 2));
                        }
                        ui.colored_label(orange, trf!("⚠  {b}   – chybí {what}", "⚠  {b}   – missing {what}"));
                    } else {
                        ui.label(RichText::new(format!("✔  {b}")).weak());
                    }
                }
            },
        );
    });
    want_usage
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if !self.update_checked {
            self.start_update_check(ctx);
        }
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        if !self.accepted {
            self.warning_ui(ctx);
        } else {
            self.main_ui(ctx);
            let (dropped, hovering) = ctx.input(|i| {
                (
                    i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(),
                    !i.raw.hovered_files.is_empty(),
                )
            });
            if !dropped.is_empty() {
                self.handle_drop(ctx, dropped);
            }
            if hovering {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
                let r = ctx.screen_rect();
                painter.rect_filled(r, 0.0, Color32::from_black_alpha(180));
                painter.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    tr!("Pusťte sem ZIP s objekty (nahraje se do RailWorks)\nnebo seznam chybějících objektů (.json)", "Drop a ZIP with objects here (it will be installed into RailWorks)\nor a list of missing objects (.json)"),
                    egui::FontId::proportional(22.0),
                    Color32::WHITE,
                );
            }
        }
    }
}

/// Režim příkazové řádky (pro testování):
///   ts-objekty-export --cli <RailWorks> <GUID[,GUID…]> [výstupní složka] [volby]
///   ts-objekty-export --cli <RailWorks> --seznam <a.json[,b.json…]> [výstupní složka] [volby]
/// Volby: --cele (celé složky), --jen-scenare, --scenar <GUID>, --ulozit-seznam <soubor.json>,
///        --zvlast (u více tratí ZIP pro každou trať), --soubory (vypíše potřebné soubory)
fn run_cli(raw: &[String]) -> i32 {
    println!("{}\n", export::WARNING);
    let mut pos: Vec<&String> = Vec::new();
    let (mut full, mut scen_only, mut scen, mut save_to, mut list_in) = (false, false, None, None, None);
    let (mut split, mut list_files, mut all_folders, mut usage) = (false, false, false, false);
    let mut compare_zip: Option<String> = None;
    let mut it = raw.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--cele" => full = true,
            "--zvlast" => split = true,
            "--soubory" => list_files = true,
            "--vsechny-slozky" => all_folders = true,
            "--pouziti" => usage = true,
            "--porovnat-zip" => compare_zip = it.next().cloned(),
            "--jen-scenare" => scen_only = true,
            "--scenar" => scen = it.next().cloned(),
            "--ulozit-seznam" => save_to = it.next().cloned(),
            "--seznam" => list_in = it.next().cloned(),
            _ => pos.push(x),
        }
    }
    let rw = PathBuf::from(pos[0]);
    let rules = dlc::Rules::load();
    let wl = dlc::Whitelist::load();
    let t0 = std::time::Instant::now();
    // s časem od začátku – pro měření jednotlivých fází
    let prog = |m: &str, _f: f32| eprintln!("{:>8.2}s  {m}", t0.elapsed().as_secs_f32());
    if let Some(z) = compare_zip {
        // porovná ZIP s RailWorks (nic nezapisuje)
        return match import::plan(&rw, &[PathBuf::from(z)], &rules, &prog) {
            Ok(p) => {
                use import::Kind;
                println!(
                    "nove {} ({}), stejne {}, jine {}, DLC {:?}, ostatni {}, trate {:?}",
                    p.count(Kind::New),
                    fmt_size(p.bytes(Kind::New)),
                    p.count(Kind::Same),
                    p.count(Kind::Different),
                    p.skipped_dlc,
                    p.other,
                    p.routes
                );
                for e in p.entries.iter().filter(|e| e.kind != Kind::Same).take(10) {
                    println!("  {:?}\t{}\tzip {:?}\tlok {:?}", e.kind, e.rel, e.zip_time.map(export::fmt_date), e.local_time.map(export::fmt_date));
                }
                0
            }
            Err(e) => {
                eprintln!("Chyba: {e}");
                1
            }
        };
    }
    if usage {
        // které tratě používají jednotlivé složky
        return match scan::route_usage(&rw, &rules, &wl, &prog) {
            Ok(u) => {
                let mut v: Vec<_> = u.into_iter().collect();
                v.sort();
                for ((p, q), routes) in v {
                    println!("{}\t{p}\\{q}\t{}", routes.len(), routes.join(" | "));
                }
                0
            }
            Err(e) => {
                eprintln!("Chyba: {e}");
                1
            }
        };
    }
    let (r, out) = if all_folders {
        (scan::all_folders(&rw, &rules, &wl, &prog), None)
    } else if let Some(lp) = list_in {
        // více seznamů oddělených čárkou
        let mut lists = Vec::new();
        for p in lp.split(',') {
            match list::MissingList::load(&PathBuf::from(p)) {
                Ok(l) => lists.push(l),
                Err(e) => {
                    eprintln!("Chyba ({p}): {e}");
                    return 1;
                }
            }
        }
        let l = list::MissingList::merge(lists);
        println!(
            "Seznam: {} objektů v {} složkách, sloučeno seznamů: {} (rozsah: {})",
            l.objects(),
            l.items.len(),
            l.merged,
            l.scope_desc
        );
        (list::analyze_list(&rw, &l, &rules, &wl, &prog), pos.get(1))
    } else {
        let Some(guids) = pos.get(1) else {
            eprintln!("Chybí GUID trati.");
            return 1;
        };
        // více tratí oddělených čárkou
        let all = scan::list_routes(&rw);
        let mut routes = Vec::new();
        for g in guids.split(',') {
            match all.iter().find(|r| r.guid.eq_ignore_ascii_case(g)) {
                Some(r) => routes.push(r.clone()),
                None => {
                    eprintln!("Trať {g} nenalezena.");
                    return 1;
                }
            }
        }
        let route = routes[0].clone();
        let scope = if scen_only || scen.is_some() {
            let only = scen.map(|g| {
                let name = scan::list_scenarios(&route)
                    .into_iter()
                    .find(|(x, _)| x.eq_ignore_ascii_case(&g))
                    .map(|(_, n)| n)
                    .unwrap_or_else(|| g.clone());
                (g, name)
            });
            Scope::Scenarios { only }
        } else {
            Scope::Route { include_scenarios: true }
        };
        if routes.len() == 1 {
            for (g, n) in scan::list_scenarios(&route) {
                println!("  scénář {g}  {n}");
            }
        }
        if split && routes.len() > 1 {
            // ZIP pro každou trať zvlášť
            let Some(out) = pos.get(2) else {
                eprintln!("Chybí výstupní složka.");
                return 1;
            };
            let o = ExportOptions { out_dir: PathBuf::from(out), include_route: false, delete_folder: false, only_needed: !full };
            let mut fail = 0;
            for r in &routes {
                match scan::analyze(&rw, r, &scope, &rules, &wl, &prog).and_then(|a| export::export(&a, &o, &prog)) {
                    Ok(x) => println!("Export {}: {} souborů, {} -> {}", r.name, x.files, fmt_size(x.bytes), x.zip.display()),
                    Err(e) => {
                        fail += 1;
                        println!("Chyba {}: {e}", r.name);
                    }
                }
            }
            return if fail == 0 { 0 } else { 1 };
        }
        (scan::analyze_many(&rw, &routes, &scope, &rules, &wl, &prog), pos.get(2))
    };
    let a = match r {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Chyba: {e}");
            return 1;
        }
    };
    println!("Rozsah: {}", a.scope.describe());
    if let Some(s) = save_to {
        let l = list::MissingList::from_analysis(&a);
        if let Err(e) = l.save(&PathBuf::from(&s)) {
            eprintln!("Chyba: {e}");
            return 1;
        }
        println!("Seznam chybějících uložen: {} objektů v {} složkách -> {s}", l.objects(), l.items.len());
    }
    println!("Trať: {} ({})", a.route.name, a.route.guid);
    for p in &a.products {
        println!(
            "  {:?}\t{}\tobjektů {}\tchybí {}\t{}",
            p.status(),
            p.rel(),
            p.blueprints.len(),
            p.missing.len(),
            fmt_size(p.bytes)
        );
        if list_files {
            for (f, size) in &p.needed {
                println!("      {f}\t{size}");
            }
        }
        for (who, bps) in &p.used_by {
            println!("      potřebuje: {who}  ({})", bps.iter().cloned().collect::<Vec<_>>().join(", "));
        }
    }
    println!("Chyby čtení: {}", a.parse_errors.len());
    for (f, e) in a.parse_errors.iter().take(10) {
        println!("  {f}: {e}");
    }
    if let Some(out) = out {
        let o = ExportOptions { out_dir: PathBuf::from(out), include_route: false, delete_folder: false, only_needed: !full };
        let prog = |m: &str, _f: f32| eprintln!("{:>8.2}s  {m}", t0.elapsed().as_secs_f32());
        match export::export(&a, &o, &prog) {
            Ok(x) => println!("Export: {} souborů, {} -> {}", x.files, fmt_size(x.bytes), x.zip.display()),
            Err(e) => {
                eprintln!("Chyba exportu: {e}");
                return 1;
            }
        }
    }
    0
}

/// Výchozí písma egui nemají některé symboly (např. „⊘“, „→“) a ukazují místo nich čtvereček.
/// Doplníme proto systémová písma Windows jako záložní – použijí se jen pro chybějící znaky.
fn install_fallback_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut fonts = egui::FontDefinitions::default();
    let mut added = Vec::new();
    for (name, file) in [("segoe_ui_symbol", "seguisym.ttf"), ("segoe_ui", "segoeui.ttf")] {
        if let Ok(data) = std::fs::read(PathBuf::from(&windir).join("Fonts").join(file)) {
            fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(egui::FontData::from_owned(data)));
            added.push(name.to_owned());
        }
    }
    if added.is_empty() {
        return;
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.extend(added.iter().cloned());
        }
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // příkazová řádka (--cli, --dump) zůstává česky
    if !args.first().is_some_and(|a| a.starts_with("--")) {
        i18n::init(true);
    }
    if args.first().map(|s| s == "--dump").unwrap_or(false) && args.len() >= 2 {
        // Ladicí výpis textových hodnot ze SERZ/XML souboru.
        struct D;
        impl serz::Visitor for D {
            fn value(&mut self, n: &str, t: Option<&str>) {
                if let Some(t) = t {
                    println!("{n} = {t}");
                }
            }
        }
        let data = std::fs::read(&args[1]).expect("soubor");
        let r = if serz::is_serz(&data) {
            serz::walk(&data, &mut D)
        } else {
            xml::walk(&xml::decode_text(&data), &mut D);
            Ok(())
        };
        println!("výsledek: {r:?}");
        std::process::exit(0);
    }
    if args.first().map(|s| s == "--cli").unwrap_or(false) && args.len() >= 2 {
        std::process::exit(run_cli(&args[1..]));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([880.0, 600.0])
            .with_title("ExportRW – export objektů z trati")
            .with_icon(window_icon::window_icon().unwrap_or_default())
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "ExportRW",
        options,
        Box::new(|cc| {
            install_fallback_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_rank_prefix_first() {
        let c: Vec<String> = ["CS_addon", "CS_addon\\Kal000px", "Kal000px", "Kal000px\\498_0pack01", "Sasule\\Clutter", "Kuju"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let s = suggest("kal", &c);
        assert_eq!(s[0], "Kal000px", "začátek celého názvu má přednost");
        assert!(s.contains(&"CS_addon\\Kal000px".to_string()), "shoda za „\\“ se nabízí taky");
        assert!(!s.contains(&"Kuju".to_string()));
        assert_eq!(suggest("cs_addon/kal", &c), vec!["CS_addon\\Kal000px".to_string()]);
        assert!(suggest("", &c).is_empty());
        assert!(suggest("kuju", &c).is_empty(), "přesná shoda se nenabízí");
    }

    #[test]
    fn out_dir_is_remembered() {
        let file = dlc::config_dir().join(OUT_DIR_FILE);
        let _ = std::fs::remove_file(&file);
        assert_eq!(load_out_dir(), None);
        save_out_dir("  D:\\Exporty TS  ");
        assert_eq!(load_out_dir().as_deref(), Some("D:\\Exporty TS"));
        save_out_dir("   ");
        assert_eq!(load_out_dir().as_deref(), Some("D:\\Exporty TS"));
        std::fs::remove_file(&file).unwrap();
    }
}
