// Vloží sestavenou aplikaci do instalátoru.
// Nejdřív je potřeba sestavit aplikaci: cargo build --release -p ts-objekty-export
use std::path::PathBuf;

fn main() {
    let src = std::env::var("TS_APP_EXE").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
            .join("..")
            .join("target")
            .join("release")
            .join("ts-objekty-export.exe")
    });
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-env-changed=TS_APP_EXE");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.exe");
    if let Err(e) = std::fs::copy(&src, &out) {
        panic!(
            "Nenalezena aplikace {} ({e}). Nejdřív spusťte: cargo build --release -p ts-objekty-export",
            src.display()
        );
    }

    // ikona instalátoru (exe i okno) – stejná jako u aplikace
    const ICON: &str = "../icon/exportrw.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rustc-env=EXPORTRW_ICON_REL={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ICON);
        res.compile().expect("Ikonu nejde vložit do exe (chybí rc.exe z Windows SDK?)");
    }
}
