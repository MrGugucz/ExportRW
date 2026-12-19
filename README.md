<div align="center">

# ExportRW

**Export objektů použitých v tratích Train Simulator Classic – bez DLC a placeného obsahu.**

[![Nejnovější verze](https://img.shields.io/github/v/release/MrGugucz/ExportRW?label=verze)](https://github.com/MrGugucz/ExportRW/releases/latest)
[![Licence: GPL v3](https://img.shields.io/badge/licence-GPL%20v3-blue.svg)](LICENSE)
![Platforma: Windows](https://img.shields.io/badge/platforma-Windows-0078D6?logo=windows)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust)

[Stáhnout](https://github.com/MrGugucz/ExportRW/releases/latest) ·
[Použití](#použití) ·
[Příkazová řádka](#příkazová-řádka) ·
[Sestavení ze zdrojů](#sestavení-ze-zdrojů)

</div>

---

ExportRW projde vybranou trať (nebo jen její scénáře), zjistí, které objekty ze složky
`Assets` používá, a zkopíruje je do samostatné složky zabalené do ZIPu. Archiv lze rozbalit
přímo do složky `RailWorks` na jiném počítači. Oficiální obsah Dovetail Games a placená DLC
se do exportu **nikdy nedostanou**.

Program dříve vycházel pod názvem *TS Objekty Export*.

> [!IMPORTANT]
> **Exportované objekty jsou určené pouze pro osobní potřebu.** Patří jejich autorům
> a bez jejich svolení je nešiřte. ExportRW záměrně vynechává DLC a další placený obsah.

## Obsah

- [Funkce](#funkce)
- [Požadavky](#požadavky)
- [Instalace](#instalace)
- [Použití](#použití)
- [Nastavení a soubory](#nastavení-a-soubory)
- [Příkazová řádka](#příkazová-řádka)
- [Jak to funguje](#jak-to-funguje)
- [Sestavení ze zdrojů](#sestavení-ze-zdrojů)
- [Licence](#licence)

## Funkce

- **Analýza trati** – celé trati, nebo jen scénářů (lokomotivy a vozy; všech scénářů nebo jednoho vybraného).
- **Ochrana DLC** – oficiální obsah (Kuju, RSC, DTG, RSDL) a známí poskytovatelé placených doplňků
  se automaticky blokují; seznam lze rozšířit.
- **Přehledná tabulka** – stav každé složky, rozbalení na jednotlivé objekty, hledání a filtry
  (Vše / Kopíruje se / Něco chybí / DLC / Vynecháno).
- **Export do ZIPu** včetně souboru `README` se seznamem zkopírovaných a vynechaných složek.
- **Více tratí najednou** – jeden společný ZIP (sdílené objekty jen jednou), nebo ZIP pro každou trať.
- **Doplnění chybějících objektů z jiného PC** – výměna seznamů chybějících objektů ve formátu JSON.
- **Seznam chybějících objektů** do schránky (např. pro dotaz na Discordu) nebo do TXT souboru.
- **Nahrání ZIPu od kamaráda do RailWorks** – nejdřív ukáže, co je nové a co už máte; vaše soubory
  se bez souhlasu nepřepíší, přepsané se zálohují a celé nahrání jde vrátit. Pak trať zkontroluje znovu.
- **Proč se složka kopíruje** – u každé složky je vidět, který objekt z jiné složky ji potřebuje.
- **Na kterých tratích se složka používá** – pravým tlačítkem na složku nebo v jejím detailu.
- **Chybějící placené DLC** – trať, která potřebuje DLC, jež nemáte, to rovnou ukáže
  (kamarád ho poslat nemůže, jde jen koupit).
- **Přetažení myší** – ZIP nebo seznam `.json` stačí pustit do okna.
- **Čeština i angličtina** – jazyk podle Windows, přepíná se tlačítkem 🌐 vpravo nahoře.
- **Automatické aktualizace** ověřované digitálním podpisem Ed25519.
- **Rychlost** – paralelní čtení disku a vlastní parser binárního formátu SERZ.

## Požadavky

- Windows 10 nebo 11 (64bit)
- Nainstalovaný **Train Simulator Classic** (RailWorks). Instalace přes Steam se najde
  automaticky, včetně dalších knihoven Steamu.

## Instalace

1. Stáhněte `ts-objekty-setup.exe` z [nejnovějšího vydání](https://github.com/MrGugucz/ExportRW/releases/latest).
2. Spusťte instalátor a zvolte cílovou složku. Instalace **nevyžaduje práva správce**.

Program při spuštění kontroluje dostupnost nové verze. Aktualizace se nainstaluje jen tehdy,
když je platně podepsaná. Odinstalace probíhá standardně přes *Nastavení → Aplikace*.

## Použití

1. **Výběr trati** – zvolte trať a rozsah analýzy (*celá trať* / *jen scénáře*) a klikněte na **Analyzovat**.
2. **Kontrola výsledku** – v tabulce zkontrolujte stav složek:

   | Značka | Význam |
   |:------:|--------|
   | ✔ | složka se zkopíruje |
   | ✖ | DLC nebo placený obsah, nekopíruje se |
   | ? | pravděpodobně DLC (obsahuje archiv `.ap`), nekopíruje se, dokud ji nepotvrdíte jako freeware |

   Složky, které kopírovat nechcete (např. neveřejné objekty), odškrtněte ve sloupci **Kopírovat**.
   Šipkou ▶ nebo kliknutím na název složku rozbalíte a uvidíte, které objekty trať používá
   a které v `Assets` chybí.
3. **Export** – klikněte na **Exportovat a zabalit do ZIP**. Výsledný archiv rozbalte do složky `RailWorks`.

Tlačítko **Do schránky** zkopíruje čitelný seznam chybějících objektů (zkrácený na 2000 znaků,
limit zprávy na Discordu), **TXT…** uloží celý seznam do souboru.

### Více tratí najednou

Zaškrtněte **více tratí najednou** a vyberte požadované tratě (seznam lze prohledávat).
Při exportu zvolíte buď **jeden společný ZIP**, ve kterém jsou objekty sdílené více tratěmi
jen jednou, nebo **samostatný ZIP pro každou trať**.

### Doplnění chybějících objektů z jiného PC

1. Na počítači, kterému objekty chybí, spusťte analýzu a zvolte **Uložit seznam chybějících** (`.json`).
2. Soubor přeneste na počítač, který objekty má, a použijte **Načíst seznamy z jiného PC**.
   Lze načíst i více seznamů najednou, společné objekty se zkopírují jen jednou.
3. Export obsahuje pouze objekty ze seznamu, které jsou na tomto počítači k dispozici (DLC nikdy).

### Nahrání ZIPu do RailWorks

Tlačítko **📦 Nahrát ZIP do RailWorks…** (nebo přetažení ZIPu do okna) nejdřív porovná obsah ZIPu
s vaší složkou RailWorks:

- **Nové** soubory se nahrají.
- **Stejné** se přeskočí.
- **Jiná verze** se **nepřepíše**, pokud ji sami nezaškrtnete – u každého souboru je velikost a datum
  u vás i v ZIPu, takže novější opravené soubory si omylem nepřepíšete starší verzí.

Přepsané soubory se zálohují do složky `zalohy` vedle programu a poslední nahrání vrátí tlačítko **↶**.
Obsah DLC a oficiální tratě se z ZIPu nikdy nenahrají. Po nahrání jde trať rovnou zkontrolovat,
jestli jí ještě něco chybí.

## Nastavení a soubory

Nastavení se mění v aplikaci tlačítkem **⚙ Nastavení** (vpravo nahoře):

- **Placený obsah (DLC)** – doplnit lze `Tvůrce` (celá složka) nebo `Tvůrce\Složka`. Oficiální obsah
  a známý payware (Kuju, RSC, DTG, RSDL, AP, JustTrains, Aerosoft, …) je zabudovaný v programu a nejde vypnout.
- **Vynechaní tvůrci a složky** – celého tvůrce vynecháte i v tabulce pravým tlačítkem na název složky.
  Složky, které od něj přesto chcete, v tabulce zaškrtněte (výjimek může být libovolně).
- **Potvrzený freeware** – složky s archivy `.ap`, které jste potvrdili, že nejsou DLC.

Do polí stačí napsat začátek názvu (např. `kal`) – našeptávač nabídne tvůrce a složky z vašeho Assets,
vybírá se šipkami a Tabem nebo kliknutím. Tlačítko **📂 Všechny složky v Assets** ukáže všechny objekty
na PC bez ohledu na trať, takže vynechání a výjimky jde nastavit dopředu.

| Soubor | Obsah |
|--------|-------|
| `nastaveni.dat` | Nastavení výše, uložené zašifrovaně – mění se jen v aplikaci. Ruční úprava se pozná a takové nastavení se nepoužije (zabudované DLC platí vždy). |
| `vystupni_slozka.txt` | Naposledy použitá výstupní složka. |
| `jazyk.txt` | Zvolený jazyk (`cs` / `en`). |
| `zalohy\` | Zálohy souborů přepsaných při nahrání ZIPu a záznamy pro jejich vrácení. |

Starší verze ukládaly nastavení do `dlc_seznam.txt`, `vynechane_slozky.txt` a `potvrzeny_freeware.txt`.
Nová verze je při prvním spuštění převezme do `nastaveni.dat` a smaže.

## Příkazová řádka

Program lze spustit i bez grafického rozhraní (hlavně pro testování a automatizaci):

```text
ts-objekty-export --cli <RailWorks> <GUID[,GUID…]> [výstupní složka] [volby]
ts-objekty-export --cli <RailWorks> --seznam <a.json[,b.json…]> [výstupní složka] [volby]
```

| Volba | Popis |
|-------|-------|
| `--cele` | kopírovat celé složky, ne jen použité objekty |
| `--jen-scenare` | analyzovat jen scénáře (lokomotivy a vozy) |
| `--scenar <GUID>` | analyzovat jen jeden scénář |
| `--ulozit-seznam <soubor.json>` | uložit seznam chybějících objektů |
| `--zvlast` | u více tratí vytvořit ZIP pro každou trať zvlášť |
| `--vsechny-slozky` | přehled všech složek v `Assets` (bez trati) |
| `--pouziti` | vypsat, na kterých tratích se které složky používají |
| `--porovnat-zip <zip>` | porovnat ZIP se složkou RailWorks, nic nezapisuje |

## Jak to funguje

1. **Načtení trati** – program čte soubory trati a scénářů, včetně binárních `.bin`
   ve formátu SERZ, které dekóduje vlastním parserem (bez nutnosti `serz.exe`).
2. **Sběr odkazů** – z načtených dat sestaví seznam blueprintů (*Provider / Product / BlueprintID*).
3. **Analýza `Assets`** – dohledá odpovídající složky, projde závislosti objektů a jejich soubory
   a každou složku porovná se seznamem DLC a s výskytem archivů `.ap`.
4. **Export** – povolené soubory zkopíruje, přidá `README` a vše zabalí do ZIPu.

## Sestavení ze zdrojů

Potřebujete [Rust](https://www.rust-lang.org/tools/install) (stable) a Windows.

```powershell
git clone https://github.com/MrGugucz/ExportRW.git
cd ExportRW
cargo build --release
```

Skript `build.ps1` sestaví aplikaci i instalátor do složky `dist\` a instalátor podepíše:

```powershell
.\build.ps1 -Key C:\cesta\k\update_private_key.txt
```

Bez klíče vznikne nepodepsaný instalátor, který automatická aktualizace odmítne.

### Struktura projektu

| Cesta | Popis |
|-------|-------|
| `src/main.rs` | grafické rozhraní (egui) a režim příkazové řádky |
| `src/scan.rs` | vyhledání instalace, načtení tratí a analýza `Assets` |
| `src/serz.rs` | parser binárního formátu SERZ |
| `src/dlc.rs` | pravidla pro rozpoznání DLC |
| `src/export.rs` | kopírování souborů a tvorba ZIPu |
| `src/list.rs` | seznamy chybějících objektů (JSON) |
| `src/import.rs` | nahrání ZIPu do RailWorks, zálohy a vrácení |
| `src/i18n.rs` | čeština / angličtina |
| `src/update.rs` | kontrola a ověření aktualizací |
| `src/bin/ts-sign.rs` | nástroj pro podepisování vydání |
| `installer/` | instalátor a odinstalátor |

### Vydání nové verze

1. Zvyšte `version` v `Cargo.toml`.
2. Vytvořte commit a tag a obojí pushněte:
   ```powershell
   git commit -am "v1.3.3"
   git tag v1.3.3
   git push
   git push origin v1.3.3
   ```
3. GitHub Actions sestaví a podepíše instalátor a zveřejní ho jako nové vydání
   (vyžaduje secret `UPDATE_SIGNING_KEY`).

## Licence

ExportRW je svobodný software šířený pod licencí **[GNU GPL v3](LICENSE)**. Smíte ho používat,
upravovat a šířit podle jejích podmínek; upravené verze musí zůstat pod stejnou licencí
a se zdrojovým kódem. Program je poskytován bez jakékoli záruky.

Licence se vztahuje pouze na tento program. Objekty, které jím zkopírujete, patří jejich
autorům a řídí se jejich vlastními podmínkami.

*Train Simulator Classic a RailWorks jsou ochranné známky Dovetail Games. ExportRW je
neoficiální komunitní nástroj a s Dovetail Games není nijak spojen.*

Copyright © 2026 MrGugucz
