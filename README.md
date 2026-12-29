# Val's RSS Reader

Ein schneller, nativer Desktop-RSS- & Atom-Feed-Reader, geschrieben in **Rust** mit **GPUI** (GPU-beschleunigtes UI-Framework von Zed) und eingebetteter **SQLite**-Datenbank.

## Features

- **GPU-beschleunigte native Oberfläche (GPUI)**: 3-Spalten-Layout mit frei skalierbaren Trennlinien (`Sidebar`, `Artikelliste`, `Artikelansicht`) und persistierter Fenster- & Spaltengeometrie.
- **4 Designs (Themes)**: Hell (Classic), Sepia (Warm), Dunkel (Slate) und Dunkel (Warm) – sofort umschaltbar.
- **Zweisprachig**: Deutsch & Englisch (inkl. lokalisierter Datumsformatierung für `Europe/Berlin` und System-Zeitzone).
- **Ordner & Feed-Verwaltung**: Aufklappbare Ordner, ungelesen-Zähler, Favicons, Inline-Umbenennung, Ordner-Zuweisung, OPML 2.0 Import & Export.
- **Performantes Backend**:
  - Paralleles asynchrones Laden über `tokio` + `reqwest` (`rustls-tls`, gzip/deflate/brotli) mit HTTP `ETag` / `If-Modified-Since` (`304 Not Modified`) Caching.
  - SQLite im WAL-Modus mit zusammengesetzten Indizes und On-Demand-Laden der Artikelinhalte.
  - Automatische Hintergrund-Aktualisierung (Manuell, 15m, 30m, 1h, 3h) sowie konfigurierbare automatische Bereinigung alter unmarkierter Artikel.
  - YouTube-Feed-Erkennung mit Vorschaubild-Karte und direktem Öffnen im Browser.
  - Tastaturkürzel: `↑` / `↓` (Artikel wechseln), `Entf` (Artikel löschen), `Esc` (Modals schließen).

## Bauen & Starten

```powershell
# Entwicklungs-Build starten
cargo run

# Komplettes Release-Paket (App + nativer Inno-Setup-Installer) direkt in den dist/-Ordner bauen
.\build-dist.ps1

# Oder einzeln bauen:
cargo build --release
iscc setup\vRSS-Setup.iss
```

Die fertigen Dateien liegen anschließend gebündelt im Ordner `dist/` (`dist/vRSS.exe` und `dist/vRSS-Setup.exe`).

