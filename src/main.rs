#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dlc;
mod export;
mod list;
mod scan;
mod serz;
mod update;
mod xml;

use eframe::egui::{self, Color32, RichText};
use export::{fmt_size, ExportOptions, ExportResult};
use scan::{Analysis, RouteInfo, Scope, Status};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

const START_WARNING: &str = "\
Tento program je určen POUZE PRO OSOBNÍ POUŽITÍ.

• Slouží k vyčlenění objektů, které používá vybraná trať, do samostatné
  složky a ZIP archivu (např. pro zálohu nebo přenos na jiný vlastní počítač).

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
    whitelist: dlc::Whitelist,
    /// složky, které uživatel nechce kopírovat
    excluded: dlc::Whitelist,
    analysis: Option<Analysis>,
    busy: bool,
    progress: (String, f32),
    error: Option<String>,
    last_export: Option<ExportResult>,
    update: Option<update::UpdateInfo>,
    update_checked: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        let rw = scan::detect_railworks().map(|p| p.display().to_string()).unwrap_or_default();
        let out = std::env::var("USERPROFILE")
            .map(|u| PathBuf::from(u).join("Documents").join("TS_export").display().to_string())
            .unwrap_or_default();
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
            rules: dlc::Rules::load(),
            whitelist: dlc::Whitelist::load(),
            excluded: dlc::Whitelist::load_excluded(),
            analysis: None,
            busy: false,
            progress: (String::new(), 0.0),
            error: None,
            last_export: None,
            update: None,
            update_checked: false,
            tx,
            rx,
        };
        app.load_routes();
        app
    }

    fn load_routes(&mut self) {
        self.routes = scan::list_routes(&PathBuf::from(&self.rw_path));
        self.sel = if self.routes.is_empty() { None } else { Some(0) };
        self.multi_sel.clear();
        self.load_scenarios();
        self.analysis = None;
        self.error = if self.rw_path.is_empty() {
            Some("Nenašel jsem instalaci RailWorks – vyberte ji ručně.".into())
        } else if self.routes.is_empty() {
            Some("V této složce nejsou žádné tratě (Content\\Routes).".into())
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
                        self.error = Some(format!("Aktualizace selhala: {e}"));
                    }
                }
                Msg::Analysis(r) => {
                    self.busy = false;
                    match r {
                        Ok(a) => {
                            self.analysis = Some(a);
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
        self.progress = ("Připravuji aktualizaci…".into(), 0.0);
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
            .set_title("Uložit seznam chybějících objektů")
            .add_filter("Seznam objektů (JSON)", &["json"])
            .set_file_name(&name)
            .save_file()
        else {
            return;
        };
        match l.save(&path) {
            Ok(()) => {
                self.error = None;
                self.list_saved = Some(format!(
                    "Seznam uložen ({} objektů v {} složkách): {}",
                    l.objects(),
                    l.items.len(),
                    path.display()
                ));
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// PC 2: načte seznam z jiného PC a dohledá ty objekty tady.
    fn start_import(&mut self, ctx: &egui::Context) {
        let Some(paths) = rfd::FileDialog::new()
            .set_title("Načíst seznamy chybějících objektů z jiného PC (lze vybrat více)")
            .add_filter("Seznam objektů (JSON)", &["json"])
            .pick_files()
        else {
            return;
        };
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
        self.rules = dlc::Rules::load();
        let rules = self.rules.clone();
        let wl = self.whitelist.clone();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.analysis = None;
        self.last_export = None;
        self.list_saved = None;
        self.error = None;
        self.progress = ("Načítám seznam…".into(), 0.0);
        std::thread::spawn(move || {
            let r = list::analyze_list(&rw, &l, &rules, &wl, &prog);
            let _ = tx.send(Msg::Analysis(r));
            ctx2.request_repaint();
        });
    }

    fn start_analysis(&mut self, ctx: &egui::Context) {
        let routes = self.chosen_routes();
        if routes.is_empty() {
            return;
        }
        self.last_batch = None;
        let rw = PathBuf::from(&self.rw_path);
        let scope = self.scope();
        self.list_saved = None;
        self.rules = dlc::Rules::load();
        let rules = self.rules.clone();
        let wl = self.whitelist.clone();
        let tx = self.tx.clone();
        let prog = self.progress_fn(ctx);
        let ctx2 = ctx.clone();
        self.busy = true;
        self.analysis = None;
        self.last_export = None;
        self.error = None;
        self.progress = ("Začínám…".into(), 0.0);
        std::thread::spawn(move || {
            let r = scan::analyze_many(&rw, &routes, &scope, &rules, &wl, &prog);
            let _ = tx.send(Msg::Analysis(r));
            ctx2.request_repaint();
        });
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        let Some(a) = self.analysis.clone() else { return };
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
            let wl = self.whitelist.clone();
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
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("⚠ VAROVÁNÍ").size(30.0).strong().color(Color32::from_rgb(220, 50, 40)));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("POUZE PRO OSOBNÍ POUŽITÍ  •  OBJEKTY Z DLC SE NIKDY NEKOPÍRUJÍ")
                        .size(16.0)
                        .strong(),
                );
            });
            ui.add_space(16.0);
            egui::Frame::group(ui.style()).inner_margin(14.0).show(ui, |ui| {
                ui.label(RichText::new(START_WARNING).size(14.5));
            });
            ui.add_space(16.0);
            ui.checkbox(
                &mut self.agree,
                RichText::new("Rozumím. Program použiji jen pro osobní potřebu a cizí obsah nebudu šířit.").size(14.0),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(self.agree, egui::Button::new(RichText::new("Pokračovat").size(15.0))).clicked() {
                    self.accepted = true;
                }
                if ui.button(RichText::new("Ukončit").size(15.0)).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }

    fn main_ui(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("banner").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("⚠ Pouze pro osobní použití – objekty z DLC se nikdy nekopírují.")
                    .color(Color32::from_rgb(220, 60, 40))
                    .strong(),
            );
            if let Some(u) = self.update.clone() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "⬆ Je dostupná nová verze {} (máte {}).",
                            u.version,
                            update::current()
                        ))
                        .color(Color32::from_rgb(70, 140, 230))
                        .strong(),
                    );
                    if ui.add_enabled(!self.busy, egui::Button::new("Aktualizovat")).clicked() {
                        self.start_update(ctx);
                    }
                    if ui.add_enabled(!self.busy, egui::Button::new("Později")).clicked() {
                        self.update = None;
                    }
                });
            }
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.add_space(6.0);
            if self.busy {
                ui.add(egui::ProgressBar::new(self.progress.1).text(&self.progress.0));
            }
            if let Some(e) = &self.error {
                ui.colored_label(Color32::from_rgb(220, 60, 40), e);
            }
            if let Some(batch) = &self.last_batch {
                let ok = batch.iter().filter(|(_, r)| r.is_ok()).count();
                ui.colored_label(
                    Color32::from_rgb(60, 170, 80),
                    format!("Hotovo: {ok} z {} tratí vyexportováno do {}", batch.len(), self.out_dir),
                );
                egui::ScrollArea::vertical().id_salt("batch").max_height(90.0).show(ui, |ui| {
                    for (name, r) in batch {
                        match r {
                            Ok(x) => ui.label(format!("✔ {name}: {} souborů ({})", x.files, fmt_size(x.bytes))),
                            Err(e) => ui.colored_label(Color32::from_rgb(220, 60, 40), format!("✖ {name}: {e}")),
                        };
                    }
                });
                if ui.button("Otevřít výstupní složku").clicked() {
                    let _ = std::process::Command::new("explorer").arg(&self.out_dir).spawn();
                }
            }
            if let Some(x) = self.last_export.clone() {
                ui.colored_label(
                    Color32::from_rgb(60, 170, 80),
                    format!("Hotovo: {} souborů ({}) → {}", x.files, fmt_size(x.bytes), x.zip.display()),
                );
                ui.horizontal(|ui| {
                    if ui.button("Otevřít výstupní složku").clicked() {
                        let _ = std::process::Command::new("explorer").arg(&self.out_dir).spawn();
                    }
                    if !x.folder_deleted && ui.button("Otevřít README").clicked() {
                        let _ = std::process::Command::new("explorer").arg(&x.folder).spawn();
                    }
                });
            }
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Export objektů z trati – Train Simulator Classic");
                ui.label(RichText::new(format!("verze {}", update::current())).weak());
            });
            ui.add_space(6.0);
            ui.add_enabled_ui(!self.busy, |ui| {
                egui::Grid::new("setup").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Složka RailWorks:");
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.rw_path).desired_width(420.0));
                        if r.lost_focus() {
                            self.load_routes();
                        }
                        if ui.button("Procházet…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.rw_path = p.display().to_string();
                                self.load_routes();
                            }
                        }
                        if ui.button("Načíst tratě").clicked() {
                            self.load_routes();
                        }
                    });
                    ui.end_row();

                    ui.label(if self.multi { "Tratě:" } else { "Trať:" });
                    let label_of = |r: &RouteInfo| {
                        let mut label = format!("{}   ({})", r.name, r.guid);
                        if r.official {
                            label.push_str("   [oficiální/DLC]");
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
                                    .unwrap_or_else(|| "– žádná –".into());
                                egui::ComboBox::from_id_salt("route").width(520.0).selected_text(text).show_ui(
                                    ui,
                                    |ui| {
                                        for (i, r) in self.routes.iter().enumerate() {
                                            ui.selectable_value(&mut self.sel, Some(i), label_of(r));
                                        }
                                    },
                                );
                            }
                            ui.checkbox(&mut self.multi, "více tratí najednou");
                        });
                        if self.multi {
                            ui.horizontal(|ui| {
                                ui.label("Hledat:");
                                ui.add(egui::TextEdit::singleline(&mut self.route_filter).desired_width(220.0));
                                let f = self.route_filter.to_lowercase();
                                let visible: Vec<usize> = (0..self.routes.len())
                                    .filter(|&i| f.is_empty() || label_of(&self.routes[i]).to_lowercase().contains(&f))
                                    .collect();
                                if ui.button("Vybrat zobrazené").clicked() {
                                    self.multi_sel.extend(visible.iter().copied());
                                }
                                if ui.button("Zrušit výběr").clicked() {
                                    self.multi_sel.clear();
                                }
                                ui.label(format!("vybráno: {}", self.multi_sel.len()));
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

                    ui.label("Co analyzovat:");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.scen_mode, false, "celou trať (objekty + vozidla)");
                        ui.radio_value(&mut self.scen_mode, true, "jen scénáře (lokomotivy a vozy)");
                    });
                    ui.end_row();

                    ui.label("");
                    if self.scen_mode && self.multi {
                        ui.label("všechny scénáře vybraných tratí");
                    } else if self.scen_mode {
                        ui.horizontal(|ui| {
                            ui.label("Scénář:");
                            let text = match self.scen_sel.and_then(|i| self.scenarios.get(i)) {
                                Some((_, n)) => n.clone(),
                                None => format!("všechny scénáře ({})", self.scenarios.len()),
                            };
                            egui::ComboBox::from_id_salt("scen").width(460.0).selected_text(text).show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.scen_sel,
                                    None,
                                    format!("všechny scénáře ({})", self.scenarios.len()),
                                );
                                for (i, (_, n)) in self.scenarios.iter().enumerate() {
                                    ui.selectable_value(&mut self.scen_sel, Some(i), n);
                                }
                            });
                        });
                    } else {
                        ui.checkbox(&mut self.include_scenarios, "Započítat i vozidla ze scénářů");
                    }
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = match (self.multi, self.scen_mode) {
                        (true, true) => format!("🔍 Analyzovat scénáře {} tratí", self.multi_sel.len()),
                        (true, false) => format!("🔍 Analyzovat {} tratí", self.multi_sel.len()),
                        (false, true) => "🔍 Analyzovat scénáře".into(),
                        (false, false) => "🔍 Analyzovat trať".into(),
                    };
                    let can = if self.multi { !self.multi_sel.is_empty() } else { self.sel.is_some() };
                    if ui.add_enabled(can, egui::Button::new(RichText::new(label).size(15.0))).clicked() {
                        self.start_analysis(ctx);
                    }
                    ui.add_space(20.0);
                    if ui
                        .button(RichText::new("📥 Načíst seznamy z jiného PC…").size(15.0))
                        .on_hover_text(
                            "Načte jeden nebo více seznamů chybějících objektů (v dialogu lze vybrat \
                             víc souborů najednou) a vyexportuje jen ty objekty, které má tento PC (bez DLC). \
                             Objekty společné více seznamům se zkopírují jen jednou.",
                        )
                        .clicked()
                    {
                        self.start_import(ctx);
                    }
                });
            });

            let mut toggles: Vec<(usize, bool)> = Vec::new();
            let mut excl_toggles: Vec<(usize, bool)> = Vec::new();
            let mut do_export = false;
            let mut do_save_list = false;
            if let Some(a) = &self.analysis {
                ui.separator();
                if let Some(src) = &a.from_list {
                    ui.label(
                        RichText::new(format!(
                            "📥 Doplnění podle seznamu z jiného PC: trať „{}“, {} objektů, seznam vytvořen {}.",
                            a.route.name, src.objects, src.created
                        ))
                        .color(Color32::from_rgb(70, 140, 230))
                        .strong(),
                    );
                } else if a.scope.scenarios_only() {
                    ui.label(RichText::new(format!("Rozsah: {}", a.scope.describe())).strong());
                }
                let count = |st: Status| a.products.iter().filter(|p| p.status() == st).count();
                let copy_bytes: u64 =
                    a.products.iter().filter(|p| p.status() == Status::Copy).map(|p| p.export_size(self.only_needed).1).sum();
                ui.label(format!(
                    "Přečteno {} souborů trati a {} objektů.  Ke kopírování: {} složek ({}).  Vynecháno vámi: {}.  DLC: {}.  Podezření na DLC: {}.  Chybí: {}.",
                    a.route_files_scanned,
                    a.blueprints_scanned,
                    count(Status::Copy),
                    fmt_size(copy_bytes),
                    count(Status::Excluded),
                    count(Status::KnownDlc),
                    count(Status::SuspectedDlc),
                    count(Status::NotInstalled)
                ));
                let h = (ui.available_height() - 130.0).max(120.0);
                egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("res").striped(true).num_columns(6).spacing([14.0, 4.0]).show(ui, |ui| {
                        ui.strong("Kopírovat").on_hover_text(
                            "Odškrtněte složky, které nechcete kopírovat (např. neveřejné objekty). \
                             Volba se zapamatuje i pro další tratě.",
                        );
                        ui.strong("Stav");
                        ui.strong("Složka");
                        ui.strong("Objektů");
                        ui.strong("Velikost");
                        ui.strong("Poznámka");
                        ui.end_row();
                        for (i, p) in a.products.iter().enumerate() {
                            if matches!(p.status(), Status::Copy | Status::Excluded | Status::SuspectedDlc) {
                                let mut c = !p.excluded;
                                if ui.checkbox(&mut c, "").changed() {
                                    excl_toggles.push((i, c));
                                }
                            } else {
                                ui.label("");
                            }
                            let (txt, col) = match p.status() {
                                Status::Copy => ("✔ kopíruje se", Color32::from_rgb(60, 170, 80)),
                                Status::Excluded => ("⊘ vynecháno vámi", Color32::from_rgb(150, 110, 200)),
                                Status::KnownDlc => ("✖ DLC", Color32::from_rgb(220, 60, 40)),
                                Status::SuspectedDlc => ("? asi DLC (.ap)", Color32::from_rgb(230, 150, 30)),
                                Status::NotInstalled => ("– chybí", Color32::GRAY),
                                Status::Unused => ("○ nepoužito", Color32::GRAY),
                            };
                            ui.colored_label(col, txt);
                            ui.label(p.rel());
                            ui.label(p.blueprints.len().to_string());
                            ui.label(if p.installed() && p.known_dlc.is_none() && !p.blueprints.is_empty() { fmt_size(p.export_size(self.only_needed).1) } else { String::new() });
                                            if p.status() == Status::Unused {
                                ui.label("jen zmíněno, žádný objekt se nepoužívá");
                            } else if p.has_ap && p.known_dlc.is_none() {
                                let mut c = p.confirmed_free;
                                if ui.checkbox(&mut c, "potvrzuji, že to NENÍ DLC").changed() {
                                    toggles.push((i, c));
                                }
                            } else if let Some(r) = &p.known_dlc {
                                ui.label(format!("pravidlo „{r}“"));
                            } else if !p.direct {
                                ui.label("závislost jiného objektu");
                            } else if !p.missing.is_empty() {
                                ui.label(format!("chybí {} objektů", p.missing.len()));
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
                });

                ui.separator();
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Výstupní složka:");
                        ui.add(egui::TextEdit::singleline(&mut self.out_dir).desired_width(420.0));
                        if ui.button("Procházet…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.out_dir = p.display().to_string();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Co kopírovat:");
                        ui.radio_value(&mut self.only_needed, true, "jen potřebné soubory použitých objektů (doporučeno)");
                        ui.radio_value(&mut self.only_needed, false, "celé složky");
                    });
                    if a.routes.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label("Více tratí:");
                            ui.radio_value(&mut self.split_export, false, "jeden společný ZIP (objekty se neopakují)");
                            ui.radio_value(&mut self.split_export, true, "ZIP pro každou trať zvlášť");
                        });
                    }
                    ui.horizontal(|ui| {
                        if a.from_list.is_none() {
                            let official = a.routes.iter().all(|r| r.official);
                            let text = match (a.scope.scenarios_only(), a.routes.len() > 1) {
                                (true, _) => "Přiložit i soubory scénářů (Content\\Routes\\…\\Scenarios)",
                                (false, false) => "Přiložit i samotnou trať (Content\\Routes)",
                                (false, true) => "Přiložit i samotné tratě (Content\\Routes, kromě oficiálních)",
                            };
                            ui.add_enabled_ui(!official, |ui| {
                                ui.checkbox(&mut self.include_route, text);
                            });
                            if official {
                                ui.label("(oficiální/DLC trať se nepřikládá)");
                            }
                        }
                        ui.checkbox(&mut self.delete_folder, "Po zabalení smazat nezabalenou složku");
                    });
                    ui.horizontal(|ui| {
                        let can = count(Status::Copy) > 0 && !self.out_dir.trim().is_empty();
                        if ui
                            .add_enabled(can, egui::Button::new(RichText::new("📦 Exportovat a zabalit do ZIP").size(15.0)))
                            .clicked()
                        {
                            do_export = true;
                        }
                        if a.from_list.is_none() {
                            ui.add_space(20.0);
                            let missing = list::MissingList::count(a);
                            if ui
                                .add_enabled(
                                    missing > 0,
                                    egui::Button::new(
                                        RichText::new(format!("💾 Uložit seznam chybějících ({missing})…")).size(15.0),
                                    ),
                                )
                                .on_hover_text(
                                    "Uloží seznam objektů, které na tomto PC chybí. Na jiném PC ho načtěte \
                                     tlačítkem „Načíst seznam z jiného PC“ a vyexportuje se jen to, co chybí.",
                                )
                                .clicked()
                            {
                                do_save_list = true;
                            }
                        }
                    });
                    if let Some(m) = &self.list_saved {
                        ui.colored_label(Color32::from_rgb(60, 170, 80), m);
                    }
                });
            }
            if do_export {
                self.start_export(ctx);
            }
            if do_save_list {
                self.save_list();
            }
            if !excl_toggles.is_empty() {
                // bez přeřazení – řádek zůstane na místě, ať se dá kliknout zpět
                if let Some(a) = &mut self.analysis {
                    for (i, copy) in excl_toggles {
                        let p = &mut a.products[i];
                        p.excluded = !copy;
                        self.excluded.set(&p.provider, &p.product, !copy);
                    }
                }
                self.last_export = None;
            }
            if !toggles.is_empty() {
                if let Some(a) = &mut self.analysis {
                    for (i, on) in toggles {
                        let p = &mut a.products[i];
                        p.confirmed_free = on;
                        self.whitelist.set(&p.provider, &p.product, on);
                    }
                    a.sort();
                }
                self.last_export = None;
            }
        });
    }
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
        }
    }
}

/// Režim příkazové řádky (pro testování):
///   ts-objekty-export --cli <RailWorks> <GUID[,GUID…]> [výstupní složka] [volby]
///   ts-objekty-export --cli <RailWorks> --seznam <a.json[,b.json…]> [výstupní složka] [volby]
/// Volby: --cele (celé složky), --jen-scenare, --scenar <GUID>, --ulozit-seznam <soubor.json>,
///        --zvlast (u více tratí ZIP pro každou trať)
fn run_cli(raw: &[String]) -> i32 {
    println!("{}\n", export::WARNING);
    let mut pos: Vec<&String> = Vec::new();
    let (mut full, mut scen_only, mut scen, mut save_to, mut list_in) = (false, false, None, None, None);
    let mut split = false;
    let mut it = raw.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--cele" => full = true,
            "--zvlast" => split = true,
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
    let prog = |m: &str, _f: f32| eprintln!("  {m}");
    let (r, out) = if let Some(lp) = list_in {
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
    }
    println!("Chyby čtení: {}", a.parse_errors.len());
    for (f, e) in a.parse_errors.iter().take(10) {
        println!("  {f}: {e}");
    }
    if let Some(out) = out {
        let o = ExportOptions { out_dir: PathBuf::from(out), include_route: false, delete_folder: false, only_needed: !full };
        let prog = |m: &str, _f: f32| eprintln!("  {m}");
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
            .with_min_inner_size([760.0, 520.0])
            .with_title("TS Classic – export objektů z trati"),
        ..Default::default()
    };
    eframe::run_native(
        "TS Classic – export objektů z trati",
        options,
        Box::new(|cc| {
            install_fallback_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}
