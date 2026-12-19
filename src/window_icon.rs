//! Ikona okna (lišta titulku, hlavní panel). Bere se z `icon/exportrw.ico` – ten obsahuje
//! obrázky jako PNG, vybere se největší do 64 px (okno víc nepotřebuje).
//! Používá ji aplikace i instalátor (`#[path]`), ikonu v exe vkládá `build.rs`.

const ICO: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", env!("EXPORTRW_ICON_REL")));

/// PNG z ICO: (šířka, data). Položky ve formátu BMP se přeskočí.
fn pngs(ico: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    if ico.len() < 6 || ico[0..4] != [0, 0, 1, 0] {
        return out;
    }
    let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    for i in 0..n {
        let e = 6 + i * 16;
        let Some(d) = ico.get(e..e + 16) else { break };
        let w = if d[0] == 0 { 256 } else { d[0] as u32 };
        let size = u32::from_le_bytes([d[8], d[9], d[10], d[11]]) as usize;
        let off = u32::from_le_bytes([d[12], d[13], d[14], d[15]]) as usize;
        if let Some(img) = ico.get(off..off.saturating_add(size)) {
            if img.starts_with(b"\x89PNG") {
                out.push((w, img));
            }
        }
    }
    out
}

pub fn window_icon() -> Option<eframe::egui::IconData> {
    let all = pngs(ICO);
    let best = all.iter().filter(|(w, _)| *w <= 64).max_by_key(|(w, _)| *w).or_else(|| all.first())?;
    eframe::icon_data::from_png_bytes(best.1).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_loads() {
        assert!(super::pngs(super::ICO).len() >= 4, "ICO má obsahovat PNG ve více velikostech");
        assert!(super::window_icon().is_some());
    }
}
