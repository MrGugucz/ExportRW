# TS Objekty Export

Nástroj pro **Train Simulator Classic**. Najde objekty, které používá vybraná trať, zkopíruje
je do nové složky a zabalí ji do ZIPu. Přiloží README se seznamem použitých složek a složek
vynechaných kvůli DLC.

> ⚠ **Pouze pro osobní použití.** Objekty z DLC a jiného placeného obsahu se nikdy nekopírují.
> Zkopírované objekty patří jejich autorům, bez jejich svolení je nešiřte.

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
   trať používá a které z nich v Assets chybí.
4. **Exportovat a zabalit do ZIP**. ZIP jde rozbalit přímo do složky RailWorks.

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
