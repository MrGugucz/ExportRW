//! Update log – co se změnilo v jednotlivých verzích (nejnovější první), česky i anglicky.

pub struct Release {
    pub version: &'static str,
    pub date: &'static str,
    pub changes: &'static [&'static str],
    pub changes_en: &'static [&'static str],
}

pub const RELEASES: &[Release] = &[
    Release {
        version: "1.5.1",
        date: "20. 12. 2026",
        changes: &[
            "Textury země se kopírují celé. Dřív v exportu chyběly díly s koncovkou _A až _H, takže země \
             mohla být u kamaráda bílá. Trať, které chybí zem, stačí vyexportovat a poslat znovu.",
            "Hlásí se i chybějící modely, kabiny, průřezy a textury země, které program dřív přehlédl. \
             Seznam chybějících tak může být o něco delší.",
            "Vlastní seznam chybějících načtený na stejném PC už nenabízí objekty, které jsou i tady bez \
             textur nebo modelu.",
            "Složka s archivem .ap, ve které není žádný potřebný objekt, se už nekopíruje.",
            "Najdou se i soubory, které mají v názvu mezeru před příponou.",
        ],
        changes_en: &[
            "Ground textures are copied completely. Parts ending in _A to _H used to be missing from the \
             export, so the ground could be white on a friend's PC. If a route is missing its ground, just \
             export it and send it again.",
            "Missing models, cabs, cross-sections and ground textures that the program used to overlook are \
             now reported. The list of missing objects may be a little longer.",
            "Loading your own missing list on the same PC no longer offers objects that lack textures or a \
             model here too.",
            "A folder with an .ap archive that contains none of the needed objects is no longer copied.",
            "Files with a space before the extension in their name are found too.",
        ],
    },
    Release {
        version: "1.5.0",
        date: "19. 12. 2026",
        changes: &[
            "Nahrání ZIPu od kamaráda do RailWorks (tlačítko „📦 Nahrát ZIP do RailWorks…“ nebo přetažení \
             do okna). Nejdřív ukáže, co je nové a co už máte. Vaše soubory se bez zaškrtnutí nepřepíšou, \
             přepsané se zálohují a celé nahrání jde vrátit tlačítkem ↶. Pak jde trať rovnou zkontrolovat.",
            "Na kterých tratích se složka používá: pravým tlačítkem na složku nebo v jejím detailu \
             (počítají se i scénáře).",
            "Proč se složka kopíruje: u složky je vidět, který objekt z jiné složky ji potřebuje.",
            "Placené DLC, které trati chybí, se ukáže zvlášť – kamarád ho poslat nemůže, jde jen koupit.",
            "ZIP nebo seznam .json stačí přetáhnout myší do okna.",
            "Anglické prostředí: jazyk podle Windows, přepíná se tlačítkem 🌐 vpravo nahoře.",
            "Soubory v exportovaném ZIPu mají skutečné datum změny.",
        ],
        changes_en: &[
            "Installing a friend's ZIP into RailWorks (the “📦 Install ZIP into RailWorks…” button or drag \
             and drop into the window). It first shows what is new and what you already have. Your files \
             aren't replaced unless you tick them, replaced files are backed up and the whole install can \
             be undone with the ↶ button. Then you can check the route right away.",
            "Which routes use a folder: right-click a folder or open its details (scenarios included).",
            "Why a folder is copied: the folder shows which object from another folder needs it.",
            "Paid DLC the route needs and you don't own is shown separately – a friend can't send it, it \
             can only be bought.",
            "A ZIP or a .json list can simply be dragged into the window.",
            "English interface: the language follows Windows and can be switched with the 🌐 button in the \
             top right.",
            "Files in the exported ZIP have their real modification date.",
        ],
    },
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
        changes_en: &[
            "Autocomplete in Settings: in the DLC and exclusion fields just type the start of a name \
             (e.g. “kal”) and pick a suggestion with the arrow keys and Tab, or by clicking.",
            "Ticking a folder of an excluded creator now only adds an exception for that creator; it is no \
             longer written into the confirmed freeware.",
            "New “📂 All folders in Assets” button: shows all objects on the PC regardless of route, so \
             exclusions and exceptions can be set in advance.",
            "New icon for the program and the installer.",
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
        changes_en: &[
            "The program detects objects that are in Assets but are missing a texture or model. They are \
             marked ⚠ in the table and go into the missing list, so your friend sends them complete.",
            "Fixed copying of textures stored in another author's folder (paths like \
             “..\\..\\..\\..\\josef72\\addon\\…”). These textures were not copied before.",
            "Update log: the “What's new” button in the top right shows the changes in all versions.",
            "Excluding a whole creator: right-click the folder name in the table. Folders you still want \
             from them (even several) you then just tick.",
            "New ⚙ Settings window: your own paid content (DLC), excluded creators with exceptions, \
             excluded folders and confirmed freeware in one place.",
            "Settings are stored encrypted in nastaveni.dat and can only be changed in the app. Paid \
             creators (Kuju, DTG, AP, JustTrains, Aerosoft…) are built in and can't be turned off. The old \
             .txt files are taken over automatically.",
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
        changes_en: &[
            "Fixed tunnels, walls and embankments without textures: the program now also reads .XSec \
             cross-sections and copies the textures they refer to.",
            "Fixed broken accented characters in route data (e.g. “Bujanovsk�_portal_2”). Such objects are \
             now found and no longer reported as missing when they are on disk.",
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
        changes_en: &[
            "The program is now called ExportRW (formerly TS Objekty Export). Desktop and Start menu \
             shortcuts are renamed during the update.",
            "The program is free software under the GNU GPL v3 licence.",
            "Adjusted notice: it is the copied objects that are for personal use only, not the program.",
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
        changes_en: &[
            "Export and ZIP packing are about 5× faster (files are read only once and compressed on \
             several threads).",
            "The folder table has search and a filter: All / Copied / Something missing / DLC / Excluded.",
            "The missing list can be copied to the clipboard (it fits into a Discord message) or saved as TXT.",
            "The program remembers the output folder.",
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
        changes_en: &[
            "Route analysis is about 6× faster (folders are scanned on several threads).",
            "Folders in the table can be expanded (▶) to show which objects are there and which are missing.",
            "The table header and the top bar are always visible.",
            "Nothing gets cut off even in a small window, the content can be scrolled.",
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
        changes_en: &[
            "Export several routes at once, into one ZIP or a separate ZIP for each route.",
            "Load several lists of missing objects at once (they are merged).",
            "Fixed uninstalling: it only deletes the program's files and waits until the program closes.",
            "Installer: when you choose your own folder for the program, it creates a subfolder so the \
             files don't get mixed with other files.",
        ],
    },
    Release {
        version: "1.1.2",
        date: "16. 12. 2026",
        changes: &["Symboly jako ⊘ a → se už nezobrazují jako čtverečky."],
        changes_en: &["Symbols such as ⊘ and → no longer show up as squares."],
    },
    Release {
        version: "1.1.1",
        date: "16. 12. 2026",
        changes: &["Vybrané složky jde vynechat z kopírování. Volba se pamatuje."],
        changes_en: &["Selected folders can be excluded from copying. The choice is remembered."],
    },
    Release {
        version: "1.1.0",
        date: "16. 12. 2026",
        changes: &[
            "Seznam chybějících objektů: na jednom PC se uloží (.json), na jiném se načte a vyexportuje \
             se jen to, co chybí.",
            "Režim „jen scénáře“: exportuje jen lokomotivy a vozy ze scénářů.",
        ],
        changes_en: &[
            "Missing objects list: save it (.json) on one PC, load it on another and only what's missing \
             gets exported.",
            "“Scenarios only” mode: exports only the locomotives and wagons from scenarios.",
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
        changes_en: &[
            "First version: finds the objects used by a route and copies them into a ZIP.",
            "Objects from DLC are never copied. The README lists the folders used and those left out \
             because of DLC.",
            "Installer and automatic updates with a verified signature.",
        ],
    },
];

#[cfg(test)]
mod tests {
    #[test]
    fn newest_entry_is_this_version() {
        assert_eq!(super::RELEASES[0].version, env!("CARGO_PKG_VERSION"), "doplň update log pro novou verzi");
    }

    #[test]
    fn every_release_is_translated() {
        for r in super::RELEASES {
            assert_eq!(r.changes.len(), r.changes_en.len(), "anglický update log verze {}", r.version);
        }
    }
}
