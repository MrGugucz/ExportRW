#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Instalátor TS Objekty Export.
//!
//! Bez parametrů:              okno instalace
//! --update --dir <složka>     tichá aktualizace (spouští ji aplikace), pak aplikaci znovu spustí
//! --silent [--dir <složka>]   tichá instalace
//! --uninstall                 odinstalace (spouští ji Windows z „Aplikace“)

use eframe::egui::{self, Color32, RichText};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use winreg::enums::*;
use winreg::RegKey;

static APP_EXE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.exe"));
const APP_NAME: &str = "TS Objekty Export";
const EXE_NAME: &str = "ts-objekty-export.exe";
const UNINST_NAME: &str = "uninstall.exe";
const REG_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TSObjektyExport";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WARNING: &str = "\
Program je určen POUZE PRO OSOBNÍ POUŽITÍ.
Nikdy nekopíruje objekty z DLC ani z jiného oficiálního či placeného obsahu.
Zkopírované objekty patří jejich autorům – bez jejich svolení je nešiřte.";

fn shell_folder(name: &str) -> Option<PathBuf> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders")
        .ok()?
        .get_value::<String, _>(name)
        .ok()
        .map(PathBuf::from)
}

fn default_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("C:\\"));
    base.join("Programs").join(APP_NAME)
}

fn registered_dir() -> Option<PathBuf> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REG_KEY)
        .ok()?
        .get_value::<String, _>("InstallLocation")
        .ok()
        .map(PathBuf::from)
}

fn start_menu_lnk() -> Option<PathBuf> {
    shell_folder("Programs").map(|p| p.join(format!("{APP_NAME}.lnk")))
}

fn desktop_lnk() -> Option<PathBuf> {
    shell_folder("Desktop").map(|p| p.join(format!("{APP_NAME}.lnk")))
}

/// Zápis souboru s opakováním – stará verze aplikace se může ještě ukončovat.
fn write_retry(path: &Path, data: &[u8]) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match fs::write(path, data) {
            Ok(()) => return Ok(()),
            Err(e) if start.elapsed() < Duration::from_secs(60) => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return Err(format!("Nelze zapsat {}: {e}. Je aplikace zavřená?", path.display())),
        }
    }
}

fn make_lnk(target: &Path, lnk: &Path) -> Result<(), String> {
    let sl = mslnk::ShellLink::new(target).map_err(|e| e.to_string())?;
    sl.create_lnk(lnk).map_err(|e| e.to_string())
}

fn install(dir: &Path, desktop: Option<bool>) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Nelze vytvořit {}: {e}", dir.display()))?;
    let exe = dir.join(EXE_NAME);
    write_retry(&exe, APP_EXE)?;

    // odinstalátor = kopie tohoto instalátoru
    let uninst = dir.join(UNINST_NAME);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me.canonicalize().ok() != uninst.canonicalize().ok() {
        let bytes = fs::read(&me).map_err(|e| e.to_string())?;
        write_retry(&uninst, &bytes)?;
    }

    if let Some(l) = start_menu_lnk() {
        let _ = make_lnk(&exe, &l);
    }
    if let (Some(want), Some(l)) = (desktop, desktop_lnk()) {
        if want {
            let _ = make_lnk(&exe, &l);
        } else {
            let _ = fs::remove_file(&l);
        }
    } else if let Some(l) = desktop_lnk() {
        // aktualizace: existujícího zástupce jen obnovit
        if l.exists() {
            let _ = make_lnk(&exe, &l);
        }
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (k, _) = hkcu.create_subkey(REG_KEY).map_err(|e| format!("Registr: {e}"))?;
    let s = |v: &str| v.to_string();
    let _ = k.set_value("DisplayName", &s(APP_NAME));
    let _ = k.set_value("DisplayVersion", &s(VERSION));
    let _ = k.set_value("Publisher", &s(APP_NAME));
    let _ = k.set_value("InstallLocation", &dir.display().to_string());
    let _ = k.set_value("DisplayIcon", &exe.display().to_string());
    let _ = k.set_value("UninstallString", &format!("\"{}\" --uninstall", uninst.display()));
    let _ = k.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --silent", uninst.display()));
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    let _ = k.set_value("EstimatedSize", &((APP_EXE.len() as u32) / 1024 * 2));
    Ok(exe)
}

fn uninstall() -> Result<(), String> {
    let dir = registered_dir().or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)));
    for l in [start_menu_lnk(), desktop_lnk()].into_iter().flatten() {
        let _ = fs::remove_file(l);
    }
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(REG_KEY);
    if let Some(dir) = dir {
        // Sami sebe smazat nemůžeme – složku smaže cmd chvíli po našem ukončení.
        if dir.join(EXE_NAME).exists() || dir.join(UNINST_NAME).exists() {
            let _ = fs::remove_file(dir.join(EXE_NAME));
            Command::new("cmd")
                .args(["/c", "ping -n 3 127.0.0.1 >nul & rmdir /s /q"])
                .arg(&dir)
                .current_dir(std::env::temp_dir())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn launch(exe: &Path) {
    let _ = Command::new(exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn();
}

// ---------------------------------------------------------------------------

#[derive(PartialEq)]
enum Screen {
    Install,
    Done(PathBuf),
    Uninstall,
    Uninstalled,
    Error(String),
}

struct App {
    screen: Screen,
    dir: String,
    desktop: bool,
    run_after: bool,
    agree: bool,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(format!("{APP_NAME} {VERSION}"));
            ui.add_space(8.0);
            let mut next: Option<Screen> = None;
            match &self.screen {
                Screen::Install => {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(RichText::new("⚠ VAROVÁNÍ").strong().color(Color32::from_rgb(220, 50, 40)));
                        ui.label(WARNING);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Složka:");
                        ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(330.0));
                    });
                    ui.checkbox(&mut self.desktop, "Zástupce na ploše");
                    ui.checkbox(&mut self.run_after, "Spustit po instalaci");
                    ui.checkbox(&mut self.agree, "Rozumím – jen pro osobní použití, bez DLC");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.agree, egui::Button::new("Nainstalovat")).clicked() {
                            next = Some(match install(Path::new(self.dir.trim()), Some(self.desktop)) {
                                Ok(exe) => Screen::Done(exe),
                                Err(e) => Screen::Error(e),
                            });
                        }
                        if ui.button("Zrušit").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
                Screen::Done(exe) => {
                    ui.label(RichText::new("✔ Nainstalováno.").color(Color32::from_rgb(60, 170, 80)));
                    ui.label(format!("{}", exe.display()));
                    ui.label("Program najdete v nabídce Start. Aktualizace si stahuje sám.");
                    if ui.button("Zavřít").clicked() {
                        if self.run_after {
                            launch(exe);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Screen::Uninstall => {
                    ui.label("Opravdu odinstalovat? Smaže se program i jeho nastavení (seznam DLC, potvrzený freeware).");
                    ui.label("Vaše exportované ZIPy ani RailWorks se nemění.");
                    ui.horizontal(|ui| {
                        if ui.button("Odinstalovat").clicked() {
                            next = Some(match uninstall() {
                                Ok(()) => Screen::Uninstalled,
                                Err(e) => Screen::Error(e),
                            });
                        }
                        if ui.button("Zrušit").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
                Screen::Uninstalled => {
                    ui.label("✔ Odinstalováno.");
                    if ui.button("Zavřít").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Screen::Error(e) => {
                    ui.colored_label(Color32::from_rgb(220, 50, 40), format!("Chyba: {e}"));
                    if ui.button("Zavřít").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            if let Some(s) = next {
                self.screen = s;
            }
        });
    }
}

fn run_gui(screen: Screen) -> eframe::Result<()> {
    let app = App {
        screen,
        dir: registered_dir().unwrap_or_else(default_dir).display().to_string(),
        desktop: true,
        run_after: true,
        agree: false,
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 330.0])
            .with_resizable(false)
            .with_title(format!("{APP_NAME} – instalace")),
        ..Default::default()
    };
    eframe::run_native(APP_NAME, opts, Box::new(|_cc| Ok(Box::new(app))))
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let dir_arg = args
        .iter()
        .position(|a| a == "--dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    if has("--uninstall") {
        if has("--silent") {
            let _ = uninstall();
            return Ok(());
        }
        return run_gui(Screen::Uninstall);
    }
    if has("--update") || has("--silent") {
        let dir = dir_arg.or_else(registered_dir).unwrap_or_else(default_dir);
        return match install(&dir, None) {
            Ok(exe) => {
                if has("--update") {
                    launch(&exe);
                }
                Ok(())
            }
            Err(e) => run_gui(Screen::Error(e)),
        };
    }
    run_gui(Screen::Install)
}
