<div align="center">

<img src="assets/icon-160.png" alt="Val's RSS Reader Icon" width="96" height="96" />

# Val's RSS Reader

**A fast, lightweight, native GPU-accelerated RSS, Atom & YouTube feed reader for Windows — built with Rust, GPUI, and SQLite.**

[![100% Vibe-Coded](https://img.shields.io/badge/100%25-Vibe--Coded-d99b4e?style=flat-square)](https://github.com/valnahrok/Vals-RSS-Reader)
[![Rust](https://img.shields.io/badge/Rust-2024-orange?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-GPUI%200.3-38bdf8?style=flat-square)](https://www.gpui.rs/)
[![Platform](https://img.shields.io/badge/Platform-Windows-0078d4?style=flat-square)](https://github.com/valnahrok/Vals-RSS-Reader)
[![OPML 2.0](https://img.shields.io/badge/OPML%202.0-Import%20%26%20Export-22c55e?style=flat-square)](#opml-20--database-portability)

<br />

![Val's RSS Reader Screenshot](assets/screenshot.png)

</div>

---

## ✨ What is Val's RSS Reader?

**Val's RSS Reader** (`vRSS`) is a distraction-free desktop RSS & Atom reader designed for speed, low resource usage, and a clean modern reading experience — **no Electron, no embedded browser bloat, no cloud account required**. All your feeds, folders, articles, and cached images stay 100% local on your machine.

### 🤖 100% Vibe-Coded

> This entire application — from the GPU-accelerated GPUI interface, custom titlebar, scrollbars, and four handcrafted themes to the async Tokio feed fetcher, WebP image cache, SQLite database layer, Windows Toast notifications, and native installer — is **100% vibe-coded**.
>
> It was created purely through iterative, conversational AI-assisted development, refining every detail of performance, ergonomics, and visual polish step by step.

---

## 🚀 Key Features

### 📰 Clean 3-Column Reading Experience

- **GPU-Accelerated Native UI ([GPUI](https://www.gpui.rs/))**: Crisp typography (`Inter`), resizable 3-column layout (Sidebar, Virtualized Article List, Reader), custom overlay scrollbars, element-anchored tooltips, and persisted window & column geometry.
- **4 Handcrafted Themes**: Switch live between **Light (Classic)**, **Sepia (Warm)**, **Dark (Slate)**, and **Dark (Warm)** — carefully tuned for eye comfort during day and night reading.
- **Smart HTML & Image Rendering**: Renders headings, formatted inline text, code blocks, quotes, tables, and clickable links natively. Low-resolution teaser thumbnails are automatically filtered out of the reader pane so articles never show blurry upscaled images.
- **YouTube Feed Support**: Subscribe directly to YouTube channel RSS feeds — video entries automatically render as clean preview cards that open straight in your browser.

### 📂 OPML 2.0 & Database Portability

- **Full OPML 2.0 Import & Export**: Effortlessly migrate your subscriptions (including nested folder hierarchies) to or from any other RSS reader.
- **Built-in SQLite Database Management**: View your live database footprint directly in Settings, create clean standalone backups (`Export`), restore an existing database (`Import`), or start fresh (`Delete` with confirmation).
- **Folder & Feed Organization**: Collapsible folders, live unread counters, automatic favicons, inline feed/folder renaming, quick folder assignment, and quick feed search (`Ctrl+F`).

### ⚡ Fast, Lean & Windows-Native

- **Concurrent Async Syncing**: Fetches up to 16 feeds in parallel via `tokio` + `reqwest` (`rustls-tls`, `gzip`/`deflate`/`brotli`) using HTTP `ETag` and `If-Modified-Since` (`304 Not Modified`) caching to avoid unnecessary network traffic and disk writes.
- **Space-Saving WebP Image Cache**: Automatically compresses and downscales cached thumbnails/article images to WebP, with instant cleanup when feeds or articles are removed.
- **Background Refresh & Auto-Cleanup**: Flexible refresh intervals (`Manual`, `15 min`, `30 min`, `1 hr`, `3 hr`) and automatic cleanup of old articles (`3 days`, `1 week`, `2 weeks`, `1 month`, or `Never`) while always keeping starred favorites safe.
- **Native Windows Integration**:
  - Optional **Windows 10/11 Toast Notifications** announcing newly published articles on background syncs.
  - Optional **Start with Windows (Autostart)** toggle right inside Settings.
  - **Bilingual (English & German)** with automatic OS language detection on first launch.

---

## ⌨️ Keyboard Shortcuts

| Shortcut   | Action                                                |
| ---------- | ----------------------------------------------------- |
| `Ctrl + F` | Open & focus feed search                              |
| `↑` / `↓`  | Navigate to previous / next article                   |
| `Delete`   | Delete currently selected article                     |
| `Esc`      | Close active dialog, search popover, or settings view |

---

## ❤️ Support

It was a projekt only for my own, but it turns out nice so anyone wants to give it a try are welcome. If you like the player or have found a use for it, feel free to buy me a coffee to make up for all the headaches I've had arguing with the AI.

[![Support on Ko-fi](https://img.shields.io/badge/Support%20on-Ko--fi-ff5e5b?style=for-the-badge&logo=ko-fi&logoColor=white)](https://ko-fi.com/valnahrok)

---

<div align="center">
  <sub>Developed with ❤️ by Valnahrok</sub>
</div>
