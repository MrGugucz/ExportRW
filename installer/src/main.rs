#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Instalátor ExportRW.
//!
//! Bez parametrů:              okno instalace
//! --update --dir <složka>     tichá aktualizace (spouští ji aplikace), pak aplikaci znovu spustí
//! --silent [--dir <složka>]   tichá instalace
//! --uninstall                 odinstalace (spouští ji Windows z „Aplikace“)

#[macro_use]
#[allow(dead_code)]
#[path = "../../src/i18n.rs"]
mod i18n;
#[path = "../../src/window_icon.rs"]
mod window_icon;

use eframe::egui::{self, Color32, RichText};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use winreg::enums::*;
use winreg::RegKey;

static APP_EXE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.exe"));
const APP_NAME: &str = "ExportRW";
/// Dřívější název – kvůli zástupcům a složce starších instalací.
const OLD_NAME: &str = "TS Objekty Export";
// Technická jména zůstávají kvůli automatickým aktualizacím starších verzí.
const EXE_NAME: &str = "ts-objekty-export.exe";
const UNINST_NAME: &str = "uninstall.exe";
const REG_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TSObjektyExport";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WARNING_EN: &str = "\
The copied objects are FOR YOUR PERSONAL USE ONLY.
The program never copies objects from DLC or other official or paid content.
The copied objects belong to their authors – don't distribute them without their permission.";

const WARNING: &str = "\
Zkopírované objekty jsou JEN PRO VAŠI OSOBNÍ POTŘEBU.
Program nikdy nekopíruje objekty z DLC ani z jiného oficiálního či placeného obsahu.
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

/// Zástupci se starým názvem (nabídka Start, plocha).
fn old_lnks() -> [Option<PathBuf>; 2] {
    let n = format!("{OLD_NAME}.lnk");
    [shell_folder("Programs").map(|p| p.join(&n)), shell_folder("Desktop").map(|p| p.join(&n))]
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
            Err(e) => return Err(trf!("Nelze zapsat {}: {e}. Je aplikace zavřená?", "Can't write {}: {e}. Is the app closed?", path.display())),
        }
    }
}

fn make_lnk(target: &Path, lnk: &Path) -> Result<(), String> {
    let sl = mslnk::ShellLink::new(target).map_err(|e| e.to_string())?;
    sl.create_lnk(lnk).map_err(|e| e.to_string())
}

/// Zástupci v nabídce Start a na ploše. `desktop`: Some = volba z instalace, None = aktualizace
/// (zástupce na ploše jen obnovit, pokud tam byl – i se starým názvem).
/// Zástupce se starým názvem se vždy nahradí novým.
fn shortcuts(
    exe: &Path,
    start: Option<PathBuf>,
    desk: Option<PathBuf>,
    old: [Option<PathBuf>; 2],
    desktop: Option<bool>,
) {
    let [old_start, old_desk] = old;
    let had_old_desktop = old_desk.as_ref().is_some_and(|l| l.exists());
    for l in [old_start, old_desk].into_iter().flatten() {
        let _ = fs::remove_file(l);
    }
    if let Some(l) = start {
        let _ = make_lnk(exe, &l);
    }
    if let Some(l) = desk {
        match desktop {
            Some(true) => {
                let _ = make_lnk(exe, &l);
            }
            Some(false) => {
                let _ = fs::remove_file(&l);
            }
            None => {
                if l.exists() || had_old_desktop {
                    let _ = make_lnk(exe, &l);
                }
            }
        }
    }
}

fn install(dir: &Path, desktop: Option<bool>) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| trf!("Nelze vytvořit {}: {e}", "Can't create {}: {e}", dir.display()))?;
    let exe = dir.join(EXE_NAME);
    write_retry(&exe, APP_EXE)?;

    // odinstalátor = kopie tohoto instalátoru
    let uninst = dir.join(UNINST_NAME);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me.canonicalize().ok() != uninst.canonicalize().ok() {
        let bytes = fs::read(&me).map_err(|e| e.to_string())?;
        write_retry(&uninst, &bytes)?;
    }

    shortcuts(&exe, start_menu_lnk(), desktop_lnk(), old_lnks(), desktop);

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (k, _) = hkcu.create_subkey(REG_KEY).map_err(|e| trf!("Registr: {e}", "Registry: {e}"))?;
    let s = |v: &str| v.to_string();
    let _ = k.set_value("DisplayName", &s(APP_NAME));
    let _ = k.set_value("DisplayVersion", &s(VERSION));
    let _ = k.set_value("Publisher", &s("MrGugucz"));
    let _ = k.set_value("InstallLocation", &dir.display().to_string());
    let _ = k.set_value("DisplayIcon", &exe.display().to_string());
    let _ = k.set_value("UninstallString", &format!("\"{}\" --uninstall", uninst.display()));
    let _ = k.set_value("QuietUninstallString", &format!("\"{}\" --uninstall --silent", uninst.display()));
    let _ = k.set_value("NoModify", &1u32);
    let _ = k.set_value("NoRepair", &1u32);
    let _ = k.set_value("EstimatedSize", &((APP_EXE.len() as u32) / 1024 * 2));
    Ok(exe)
}

/// Soubory, které program do své složky zapisuje. Maže se jen tohle – nikdy celá složka,
/// kdyby ji uživatel zvolil třeba jako Dokumenty.
const OWN_FILES: &[&str] = &[
    EXE_NAME,
    UNINST_NAME,
    "dlc_seznam.txt",
    "vystupni_slozka.txt",
    "potvrzeny_freeware.txt",
    "vynechane_slozky.txt",
    "nastaveni.dat",
    "jazyk.txt",
];

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Skript, který počká, až se odinstalátor ukončí (uživatel zavře okno), smaže ho
/// a pak odstraní složku – ale jen pokud zůstala prázdná.
fn cleanup_script(pid: u32, files: &[PathBuf], dir: &Path) -> String {
    let q = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let mut s = format!("Wait-Process -Id {pid} -ErrorAction SilentlyContinue\n");
    for f in files {
        s.push_str(&format!(
            "for ($i = 0; $i -lt 40 -and (Test-Path -LiteralPath {0}); $i++) {{ \
             try {{ Remove-Item -LiteralPath {0} -Force -ErrorAction Stop }} catch {{ Start-Sleep -Milliseconds 500 }} }}\n",
            q(f)
        ));
    }
    // neprázdnou složku (cizí soubory) necháme být
    s.push_str(&format!("try {{ [IO.Directory]::Delete({}) }} catch {{ }}\nexit 0\n", q(dir)));
    s
}

fn uninstall() -> Result<(), String> {
    let me = std::env::current_exe().ok();
    let dir = registered_dir().or_else(|| me.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)));
    let mut deferred = Vec::new();
    if let Some(dir) = &dir {
        // Běžící program nejde smazat – pak raději nic neměnit a říct to uživateli.
        let exe = dir.join(EXE_NAME);
        if exe.exists() && fs::remove_file(&exe).is_err() {
            return Err(tr!("Program ExportRW je právě spuštěný. Zavřete ho a spusťte odinstalaci znovu.", "ExportRW is running right now. Close it and run the uninstaller again.").into());
        }
        for f in OWN_FILES {
            let p = dir.join(f);
            if !p.exists() {
                continue;
            }
            if me.as_deref().map(|m| same_file(m, &p)).unwrap_or(false) || fs::remove_file(&p).is_err() {
                // sami sebe smazat nemůžeme – smaže se po ukončení
                deferred.push(p);
            }
        }
    }
    for l in [start_menu_lnk(), desktop_lnk()].into_iter().chain(old_lnks()).flatten() {
        let _ = fs::remove_file(l);
    }
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(REG_KEY);

    if let Some(dir) = dir {
        let script = cleanup_script(std::process::id(), &deferred, &dir);
        let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand"])
            .arg(base64(&utf16))
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| trf!("Nelze dokončit mazání: {e}", "Can't finish deleting: {e}"))?;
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
                        ui.label(RichText::new(tr!("⚠ VAROVÁNÍ", "⚠ WARNING")).strong().color(Color32::from_rgb(220, 50, 40)));
                        ui.label(tr!(WARNING, WARNING_EN));
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(tr!("Složka:", "Folder:"));
                        ui.add(egui::TextEdit::singleline(&mut self.dir).desired_width(300.0));
                        if ui.button(tr!("Procházet…", "Browse…")).clicked() {
                            let start = PathBuf::from(self.dir.trim());
                            let mut dlg = rfd::FileDialog::new().set_title(tr!("Kam nainstalovat ExportRW", "Where to install ExportRW"));
                            if let Some(parent) = start.parent().filter(|p| p.exists()) {
                                dlg = dlg.set_directory(parent);
                            }
                            if let Some(p) = dlg.pick_folder() {
                                // do vybrané složky přidáme vlastní podsložku programu
                                let named = p.file_name().map(|n| n.to_string_lossy() == APP_NAME || n.to_string_lossy() == OLD_NAME).unwrap_or(false);
                                self.dir = if named { p } else { p.join(APP_NAME) }.display().to_string();
                            }
                        }
                    });
                    ui.checkbox(&mut self.desktop, tr!("Zástupce na ploše", "Desktop shortcut"));
                    ui.checkbox(&mut self.run_after, tr!("Spustit po instalaci", "Run after installing"));
                    ui.checkbox(&mut self.agree, tr!("Rozumím – zkopírované objekty jen pro osobní potřebu, bez DLC", "I understand – copied objects for personal use only, no DLC"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.agree, egui::Button::new(tr!("Nainstalovat", "Install"))).clicked() {
                            next = Some(match install(Path::new(self.dir.trim()), Some(self.desktop)) {
                                Ok(exe) => Screen::Done(exe),
                                Err(e) => Screen::Error(e),
                            });
                        }
                        if ui.button(tr!("Zrušit", "Cancel")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
                Screen::Done(exe) => {
                    ui.label(RichText::new(tr!("✔ Nainstalováno.", "✔ Installed.")).color(Color32::from_rgb(60, 170, 80)));
                    ui.label(format!("{}", exe.display()));
                    ui.label(tr!("Program najdete v nabídce Start. Aktualizace si stahuje sám.", "You'll find the program in the Start menu. It downloads updates by itself."));
                    if ui.button(tr!("Zavřít", "Close")).clicked() {
                        if self.run_after {
                            launch(exe);
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Screen::Uninstall => {
                    ui.label(tr!("Opravdu odinstalovat? Smaže se program i jeho nastavení (seznam DLC, potvrzený freeware, vynechané složky).", "Really uninstall? The program and its settings (DLC list, confirmed freeware, excluded folders) will be deleted."));
                    ui.label(tr!("Vaše exportované ZIPy ani RailWorks se nemění.", "Your exported ZIPs and RailWorks are not changed."));
                    ui.horizontal(|ui| {
                        if ui.button(tr!("Odinstalovat", "Uninstall")).clicked() {
                            next = Some(match uninstall() {
                                Ok(()) => Screen::Uninstalled,
                                Err(e) => Screen::Error(e),
                            });
                        }
                        if ui.button(tr!("Zrušit", "Cancel")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                }
                Screen::Uninstalled => {
                    ui.label(tr!("✔ Odinstalováno.", "✔ Uninstalled."));
                    ui.label(tr!("Zbylé soubory se smažou po zavření tohoto okna.", "The remaining files are deleted when you close this window."));
                    if ui.button(tr!("Zavřít", "Close")).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Screen::Error(e) => {
                    ui.colored_label(Color32::from_rgb(220, 50, 40), trf!("Chyba: {e}", "Error: {e}"));
                    if ui.button(tr!("Zavřít", "Close")).clicked() {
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
            .with_title(trf!("{APP_NAME} – instalace", "{APP_NAME} – setup"))
            .with_icon(window_icon::window_icon().unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        opts,
        Box::new(|cc| {
            install_fallback_fonts(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// Záložní systémová písma pro symboly, které výchozí písmo egui nemá (✔, ⚠ …).
fn install_fallback_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut fonts = egui::FontDefinitions::default();
    let mut added = Vec::new();
    for (name, file) in [("segoe_ui_symbol", "seguisym.ttf"), ("segoe_ui", "segoeui.ttf")] {
        if let Ok(data) = fs::read(PathBuf::from(&windir).join("Fonts").join(file)) {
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
    i18n::init(true);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_ok() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    /// Simulace: odinstalátor ještě běží (proces), po jeho skončení se smaže jen
    /// náš soubor; složka s cizím souborem zůstane, prázdná složka zmizí.
    #[test]
    fn cleanup_waits_and_keeps_foreign_files() {
        let base = std::env::temp_dir().join("ts uninstall test 'x'");
        let _ = fs::remove_dir_all(&base);
        let keep = base.join("se souborem");
        let empty = base.join("prazdna");
        for d in [&keep, &empty] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join(UNINST_NAME), b"x").unwrap();
        }
        fs::write(keep.join("moje.txt"), b"cizi").unwrap();
        for d in [&keep, &empty] {
            let mut holder = Command::new("ping").args(["-n", "3", "127.0.0.1"]).spawn().unwrap();
            let script = cleanup_script(holder.id(), &[d.join(UNINST_NAME)], d);
            let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            let t = Instant::now();
            let st = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
                .arg(base64(&utf16))
                .status()
                .unwrap();
            assert!(st.success());
            assert!(t.elapsed() >= Duration::from_millis(1500), "skript nepočkal na proces");
            let _ = holder.wait();
        }
        assert!(!keep.join(UNINST_NAME).exists());
        assert!(keep.join("moje.txt").exists(), "cizí soubor se nesmí smazat");
        assert!(!empty.exists(), "prázdná složka má zmizet");
        let _ = fs::remove_dir_all(&base);
    }

    /// Přejmenování při aktualizaci: staré zástupce zmizí, nové vzniknou – na ploše jen tehdy,
    /// když tam starý byl.
    #[test]
    fn update_renames_shortcuts() {
        let base = std::env::temp_dir().join(format!("ts lnk test {}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (start, desk, prog) = (base.join("start"), base.join("plocha"), base.join("program"));
        for d in [&start, &desk, &prog] {
            fs::create_dir_all(d).unwrap();
        }
        let exe = prog.join(EXE_NAME);
        fs::write(&exe, b"x").unwrap();
        let new_s = start.join(format!("{APP_NAME}.lnk"));
        let new_d = desk.join(format!("{APP_NAME}.lnk"));
        let old_s = start.join(format!("{OLD_NAME}.lnk"));
        let old_d = desk.join(format!("{OLD_NAME}.lnk"));
        let old = || [Some(old_s.clone()), Some(old_d.clone())];

        // 1) aktualizace, starý zástupce jen v nabídce Start
        make_lnk(&exe, &old_s).unwrap();
        shortcuts(&exe, Some(new_s.clone()), Some(new_d.clone()), old(), None);
        assert!(!old_s.exists() && new_s.exists());
        assert!(!new_d.exists(), "na ploše zástupce nebyl, nemá vzniknout");

        // 2) aktualizace, starý zástupce i na ploše
        fs::remove_file(&new_s).unwrap();
        make_lnk(&exe, &old_s).unwrap();
        make_lnk(&exe, &old_d).unwrap();
        shortcuts(&exe, Some(new_s.clone()), Some(new_d.clone()), old(), None);
        assert!(!old_s.exists() && !old_d.exists());
        assert!(new_s.exists() && new_d.exists());

        // 3) další aktualizace: nový zástupce na ploše zůstane
        shortcuts(&exe, Some(new_s.clone()), Some(new_d.clone()), old(), None);
        assert!(new_s.exists() && new_d.exists());

        // 4) instalace bez zástupce na ploše ho odstraní
        shortcuts(&exe, Some(new_s.clone()), Some(new_d.clone()), old(), Some(false));
        assert!(new_s.exists() && !new_d.exists());
        let _ = fs::remove_dir_all(&base);
    }
}
