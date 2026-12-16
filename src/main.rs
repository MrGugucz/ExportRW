#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dlc;
mod export;
mod scan;
mod serz;
mod update;
mod xml;

use eframe::egui::{self, Color32, RichText};
use export::{fmt_size, ExportOptions, ExportResult};
use scan::{Analysis, RouteInfo, Status};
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
    UpdateAvailable(update::UpdateInfo),
    UpdateStarted(Result<(), String>),
}

struct App {
    accepted: bool,
    agree: bool,
    rw_path: String,
    routes: Vec<RouteInfo>,
    sel: Option<usize>,
    include_scenarios: bool,
    include_route: bool,
    delete_folder: bool,
    only_needed: bool,
    out_dir: String,
    rules: dlc::Rules,
    whitelist: dlc::Whitelist,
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
            include_scenarios: true,
            include_route: false,
            delete_folder: false,
            only_needed: true,
            out_dir: out,
            rules: dlc::Rules::load(),
            whitelist: dlc::Whitelist::load(),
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

    fn start_analysis(&mut self, ctx: &egui::Context) {
        let Some(i) = self.sel else { return };
        let route = self.routes[i].clone();
        let rw = PathBuf::from(&self.rw_path);
        let inc = self.include_scenarios;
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
            let r = scan::analyze(&rw, &route, inc, &rules, &wl, &prog);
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
        self.error = None;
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

                    ui.label("Trať:");
                    let text = self
                        .sel
                        .map(|i| format!("{}   ({})", self.routes[i].name, self.routes[i].guid))
                        .unwrap_or_else(|| "– žádná –".into());
                    let before = self.sel;
                    egui::ComboBox::from_id_salt("route").width(560.0).selected_text(text).show_ui(ui, |ui| {
                        for (i, r) in self.routes.iter().enumerate() {
                            let mut label = format!("{}   ({})", r.name, r.guid);
                            if r.official {
                                label.push_str("   [oficiální/DLC]");
                            }
                            ui.selectable_value(&mut self.sel, Some(i), label);
                        }
                    });
                    if before != self.sel {
                        self.analysis = None;
                        self.last_export = None;
                    }
                    ui.end_row();

                    ui.label("");
                    ui.checkbox(&mut self.include_scenarios, "Započítat i vozidla ze scénářů");
                    ui.end_row();
                });
                ui.add_space(6.0);
                if ui
                    .add_enabled(self.sel.is_some(), egui::Button::new(RichText::new("🔍 Analyzovat trať").size(15.0)))
                    .clicked()
                {
                    self.start_analysis(ctx);
                }
            });

            let mut toggles: Vec<(usize, bool)> = Vec::new();
            let mut do_export = false;
            if let Some(a) = &self.analysis {
                ui.separator();
                let count = |st: Status| a.products.iter().filter(|p| p.status() == st).count();
                let copy_bytes: u64 =
                    a.products.iter().filter(|p| p.status() == Status::Copy).map(|p| p.export_size(self.only_needed).1).sum();
                ui.label(format!(
                    "Přečteno {} souborů trati a {} objektů.  Ke kopírování: {} složek ({}).  DLC: {}.  Podezření na DLC: {}.  Chybí: {}.",
                    a.route_files_scanned,
                    a.blueprints_scanned,
                    count(Status::Copy),
                    fmt_size(copy_bytes),
                    count(Status::KnownDlc),
                    count(Status::SuspectedDlc),
                    count(Status::NotInstalled)
                ));
                let h = (ui.available_height() - 130.0).max(120.0);
                egui::ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("res").striped(true).num_columns(5).spacing([14.0, 4.0]).show(ui, |ui| {
                        ui.strong("Stav");
                        ui.strong("Složka");
                        ui.strong("Objektů");
                        ui.strong("Velikost");
                        ui.strong("Poznámka");
                        ui.end_row();
                        for (i, p) in a.products.iter().enumerate() {
                            let (txt, col) = match p.status() {
                                Status::Copy => ("✔ kopíruje se", Color32::from_rgb(60, 170, 80)),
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
                    ui.horizontal(|ui| {
                        let official = a.route.official;
                        ui.add_enabled_ui(!official, |ui| {
                            ui.checkbox(&mut self.include_route, "Přiložit i samotnou trať (Content\\Routes)");
                        });
                        if official {
                            ui.label("(oficiální/DLC trať se nepřikládá)");
                        }
                        ui.checkbox(&mut self.delete_folder, "Po zabalení smazat nezabalenou složku");
                    });
                    let can = count(Status::Copy) > 0 && !self.out_dir.trim().is_empty();
                    if ui
                        .add_enabled(can, egui::Button::new(RichText::new("📦 Exportovat a zabalit do ZIP").size(15.0)))
                        .clicked()
                    {
                        do_export = true;
                    }
                });
            }
            if do_export {
                self.start_export(ctx);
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
///   ts-objekty-export --cli <RailWorks> <GUID trati> [výstupní složka]
fn run_cli(args: &[String]) -> i32 {
    println!("{}\n", export::WARNING);
    let rw = PathBuf::from(&args[0]);
    let Some(route) = scan::list_routes(&rw).into_iter().find(|r| r.guid.eq_ignore_ascii_case(&args[1])) else {
        eprintln!("Trať {} nenalezena.", args[1]);
        return 1;
    };
    let rules = dlc::Rules::load();
    let wl = dlc::Whitelist::load();
    let prog = |m: &str, _f: f32| eprintln!("  {m}");
    let a = match scan::analyze(&rw, &route, true, &rules, &wl, &prog) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Chyba: {e}");
            return 1;
        }
    };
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
    if let Some(out) = args.get(2) {
        let full = args.get(3).map(|s| s == "--cele").unwrap_or(false);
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
    if args.first().map(|s| s == "--cli").unwrap_or(false) && args.len() >= 3 {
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
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
