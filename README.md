# ExportRW

Nástroj pro **Train Simulator Classic**. Najde objekty, které používá vybraná trať, zkopíruje
je do nové složky a zabalí ji do ZIPu. Přiloží README se seznamem použitých složek a složek
vynechaných kvůli DLC. (Dřív se jmenoval TS Objekty Export.)

> ⚠ **Zkopírované objekty jsou jen pro vaši osobní potřebu.** Objekty z DLC a jiného
> placeného obsahu se nikdy nekopírují. Zkopírované objekty patří jejich autorům, bez jejich
> svolení je nešiřte.

## Instalace
Stáhněte `ts-objekty-setup.exe` z [Releases](../../releases/latest) a spusťte ho.
Nepotřebuje práva správce. Odinstalace jde přes *Nastavení → Aplikace*.

Program po spuštění sám kontroluje nové verze. Aktualizace se nainstaluje jen tehdy,
když sedí její podpis (Ed25519).

## Použití
1. Vyberte trať a co analyzovat: **celou trať**, nebo **jen scénáře** (lokomotivy a vozy,
   všechny scénáře nebo jeden vybraný) → **Analyzovat**.
2. Zkontrolujte tabulku (✔ kopíruje se, ✖ DLC, ? asi DLC kvůli archivu `.ap`).
3. Složky, které nechcete kopírovat (např. neveřejné objekty), odškrtněte ve sloupci
   **Kopírovat**. Volba se pamatuje v `vynechane_slozky.txt` vedle programu.
   Šipkou ▶ (nebo kliknutím na název) rozbalíte složku a uvidíte, které její objekty
   trať používá a které z nich v Assets chybí. Nad tabulkou je hledání (složka i objekt)
   a filtr: Vše / Kopíruje se / Něco chybí / DLC / Vynecháno.
4. **Exportovat a zabalit do ZIP**. ZIP jde rozbalit přímo do složky RailWorks.
   Výstupní složka se pamatuje (`vystupni_slozka.txt` vedle programu).

**Do schránky** zkopíruje čitelný seznam chybějících objektů, třeba pro dotaz na Discordu,
kde je sehnat (zkrátí se na 2000 znaků). **TXT…** uloží celý seznam do souboru.

### Více tratí najednou
Zaškrtněte **více tratí najednou** a vyberte tratě (jde i hledat). Při exportu zvolíte
**jeden společný ZIP** (objekty společné více tratím jsou v něm jen jednou), nebo
**ZIP pro každou trať zvlášť**.

### Doplnění chybějících objektů z jiného PC
1. Na PC, kterému objekty chybí: analýza → **Uložit seznam chybějících** (soubor `.json`).
2. Seznam přeneste na PC, které objekty má, a dejte **Načíst seznamy z jiného PC**.
   V dialogu jde vybrat i víc seznamů najednou, stejné objekty se zkopírují jen jednou.
3. Export obsahuje jen objekty ze seznamu, které tento PC má (DLC nikdy).

Seznam blokovaného DLC je v `dlc_seznam.txt` vedle programu a dá se doplnit.

## Vydání nové verze
1. Zvyšte `version` v `Cargo.toml`.
2. `git commit -am "v1.0.1"; git tag v1.0.1; git push; git push origin v1.0.1`.
3. GitHub Actions sestaví a podepíše instalátor a zveřejní ho (secret `UPDATE_SIGNING_KEY`).

Lokálně: `.\build.ps1 -Key cesta\k\update_private_key.txt` → `dist\`.

## Licence
Program je svobodný software pod licencí **GNU GPL verze 3** (viz [LICENSE](LICENSE)).
Smíte ho používat, upravovat a šířit podle jejích podmínek; upravené verze musí zůstat
pod stejnou licencí i se zdrojovým kódem. Program je poskytován bez jakékoli záruky.

Licence se týká jen tohoto programu. Objekty, které jím zkopírujete, patří jejich autorům
a platí pro ně jejich vlastní podmínky.

Copyright © 2026 MrGugucz
