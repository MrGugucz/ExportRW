//! Update log – co se změnilo v jednotlivých verzích (nejnovější první).

pub struct Release {
    pub version: &'static str,
    pub date: &'static str,
    pub changes: &'static [&'static str],
}

pub const RELEASES: &[Release] = &[
    Release {
        version: "1.4.1",
        date: "19. 12. 2026",
        changes: &[
            "Našeptávač v Nastavení: do polí pro DLC a vynechání stačí napsat začátek názvu (např. „kal“), \
             návrh se vybere šipkami a Tabem nebo kliknutím.",
            "Zaškrtnutí složky u vynechaného tvůrce teď udělá jen výjimku u toho tvůrce, nezapisuje se \
             do potvrzeného freewaru.",
            "Nové tlačítko „📂 Všechny složky v Assets“: ukáže všechny objekty na PC bez ohledu na trať, \
             takže vynechání a výjimky jde nastavit dopředu.",
            "Nová ikona programu i instalátoru.",
        ],
    },
    Release {
        version: "1.4.0",
        date: "19. 12. 2026",
        changes: &[
            "Program pozná objekty, které v Assets jsou, ale chybí jim textura nebo model. V tabulce \
             jsou označené ⚠ a uloží se do seznamu chybějících, takže je kamarád pošle celé.",
            "Opraveno kopírování textur, které leží ve složce jiného autora (cesty typu \
             „..\\..\\..\\..\\josef72\\addon\\…“). Dřív se tyto textury nekopírovaly.",
            "Update log: tlačítko „Co je nového“ vpravo nahoře ukazuje změny ve všech verzích.",
            "Vynechání celého tvůrce: pravým tlačítkem na název složky v tabulce. Složky, které od něj \
             přesto chcete (třeba i víc), pak jen zaškrtnete.",
            "Nové okno ⚙ Nastavení: vlastní placený obsah (DLC), vynechaní tvůrci s výjimkami, vynechané \
             složky a potvrzený freeware na jednom místě.",
            "Nastavení se ukládá zašifrovaně do nastaveni.dat a mění se jen v aplikaci. Placení tvůrci \
             (Kuju, DTG, AP, JustTrains, Aerosoft…) jsou zabudovaní a nejdou vypnout. Staré .txt soubory \
             se převezmou automaticky.",
        ],
    },
    Release {
        version: "1.3.3",
        date: "19. 12. 2026",
        changes: &[
            "Opraveny tunely, zdi a náspy bez textur: program nově čte i průřezy .XSec a kopíruje textury, \
             na které odkazují.",
            "Opravena poškozená diakritika v datech tratě (např. „Bujanovsk�_portal_2“). Takové objekty \
             se teď najdou a už se nehlásí jako chybějící, i když na disku jsou.",
        ],
    },
    Release {
        version: "1.3.2",
        date: "17. 12. 2026",
        changes: &[
            "Program se jmenuje ExportRW (dřív TS Objekty Export). Zástupci na ploše a v nabídce Start \
             se při aktualizaci přejmenují.",
            "Program je svobodný software pod licencí GNU GPL v3.",
            "Upravené upozornění: jen pro osobní potřebu jsou zkopírované objekty, ne program.",
        ],
    },
    Release {
        version: "1.3.1",
        date: "17. 12. 2026",
        changes: &[
            "Export a balení do ZIPu jsou zhruba 5× rychlejší (soubory se čtou jen jednou a komprimují \
             na více vláknech).",
            "Tabulka složek má hledání a filtr: Vše / Kopíruje se / Něco chybí / DLC / Vynecháno.",
            "Seznam chybějících objektů jde zkopírovat do schránky (vejde se do zprávy na Discordu) \
             nebo uložit jako TXT.",
            "Program si pamatuje výstupní složku.",
        ],
    },
    Release {
        version: "1.3.0",
        date: "17. 12. 2026",
        changes: &[
            "Analýza tratě je zhruba 6× rychlejší (složky se procházejí na více vláknech).",
            "Složky v tabulce jdou rozkliknout (▶) a ukážou, které objekty v nich jsou a které chybí.",
            "Záhlaví tabulky a horní lišta jsou vidět vždy.",
            "Ani v malém okně se nic neořízne, obsah se dá posouvat.",
        ],
    },
    Release {
        version: "1.2.0",
        date: "17. 12. 2026",
        changes: &[
            "Export více tratí najednou, do jednoho ZIPu nebo do ZIPu pro každou trať zvlášť.",
            "Načtení více seznamů chybějících objektů najednou (sloučí se).",
            "Opravena odinstalace: maže jen soubory programu a počká, až se program ukončí.",
            "Instalátor: při výběru vlastní složky pro program vytvoří podsložku, takže se nerozsype \
             mezi jiné soubory.",
        ],
    },
    Release {
        version: "1.1.2",
        date: "16. 12. 2026",
        changes: &["Symboly jako ⊘ a → se už nezobrazují jako čtverečky."],
    },
    Release {
        version: "1.1.1",
        date: "16. 12. 2026",
        changes: &["Vybrané složky jde vynechat z kopírování. Volba se pamatuje."],
    },
    Release {
        version: "1.1.0",
        date: "16. 12. 2026",
        changes: &[
            "Seznam chybějících objektů: na jednom PC se uloží (.json), na jiném se načte a vyexportuje \
             se jen to, co chybí.",
            "Režim „jen scénáře“: exportuje jen lokomotivy a vozy ze scénářů.",
        ],
    },
    Release {
        version: "1.0.0",
        date: "16. 12. 2026",
        changes: &[
            "První verze: najde objekty použité v trati a zkopíruje je do ZIPu.",
            "Objekty z DLC se nikdy nekopírují. README uvádí použité složky i ty vynechané kvůli DLC.",
            "Instalátor a automatické aktualizace s ověřeným podpisem.",
        ],
    },
];

#[cfg(test)]
mod tests {
    #[test]
    fn newest_entry_is_this_version() {
        assert_eq!(super::RELEASES[0].version, env!("CARGO_PKG_VERSION"), "doplň update log pro novou verzi");
    }
}