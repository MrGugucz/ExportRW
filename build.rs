// Vloží ikonu icon/exportrw.ico do exe (Průzkumník, zástupci) a předá cestu k ní
// pro ikonu okna (src/window_icon.rs).
fn main() {
    const ICON: &str = "icon/exportrw.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rustc-env=EXPORTRW_ICON_REL={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ICON);
        res.compile().expect("Ikonu nejde vložit do exe (chybí rc.exe z Windows SDK?)");
    }
}
