# emu8086-native — javascript

[English](#english) | [Türkçe](#türkçe)

---

## English

Standalone React 19 + Vite 6 + TypeScript web IDE, virtual hardware devices, and Node CLI (`src/cli/index.ts`) compatible bit-for-bit with `emu8086 v4.08`. Requires only Node.js (no Rust or GTK needed).

**Try it in your browser: <https://emirberasoguk.github.io/RetroProc/>** — no install needed. A push to this branch rebuilds and redeploys it through [the Pages workflow](.github/workflows/pages.yml).

### Branches

| Branch | UI / Stack | Contents |
| :--- | :--- | :--- |
| `main` | Native Rust + GTK3/Cairo | Primary release: `emu8086-native` Win95 desktop app, `emu8086_core`, `emu8086-lsp`, `emu8086-mcp` |
| `egui` | Pure Rust (`eframe`/`egui`) | Cross-platform desktop IDE without GTK dependencies (`crates/emu8086-gui`), `emu8086_core`, `emu8086-lsp` |
| `rune` | Pure Rust (`anomalyco/rune` GPU) | GPU-rendered IDE (`crates/emu8086-rune`), `crates/emu8086-smart`, `emu8086_core` |
| **`javascript`** *(this branch)* | React 19 + Vite + TypeScript | Standalone web IDE, virtual devices, and CLI (`src/`, `tests/`) |

### Directory Structure

| Path | Contents |
| :--- | :--- |
| `src/core/` | 8086 assembler, preprocessor, encoder, disassembler, CPU executor, and BIOS/DOS interrupts |
| `src/devices/` | Virtual devices: LED display, traffic lights, stepper motor, robot, thermometer, printer, simple I/O, and VGA |
| `src/ui/` | React Win95 web IDE with registers, memory, flags, and screen panels |
| `src/cli/` | Command-line runner for assembling and executing `.asm` files (`src/cli/index.ts`) |
| `tests/` | Vitest correctness, virtual device, and `emu8086.exe` oracle parity suite (`25/25` passing) |
| `screenshots/` | Web IDE screenshot (`screenshots/web/`) |
| `specs/` | Reverse-engineering specifications for `emu8086 v4.08` |

### Screenshots

![Web IDE](screenshots/web/01_web_ide.png)

### Setup, Run & Tests

```bash
# Install dependencies
npm ci

# Start the Vite dev server (default port: 4086)
npm run dev

# Run the Vitest suite (3 files, 25 tests)
npm test

# Type-check and build for production
npm run build

# Run an assembly file from the CLI
npm run cli -- <file.asm>
```

---

## Türkçe

Bit-for-bit `emu8086 v4.08` uyumlu 8086 assembler, disassembler, CPU emülatörü, sanal donanım aygıtları ve Node CLI'dan oluşan bağımsız React 19 + Vite 6 + TypeScript web IDE sürümü. Yalnızca Node.js gerektirir; Rust veya GTK kurulumu gerekmez.

**Tarayıcıda deneyin: <https://emirberasoguk.github.io/RetroProc/>** — kurulum gerektirmez. Bu dala yapılan her push, [Pages workflow'u](.github/workflows/pages.yml) üzerinden yeniden derleyip yayınlar.

### Dallar

| Dal | Arayüz / Teknoloji | İçerik |
| :--- | :--- | :--- |
| `main` | Native Rust + GTK3/Cairo | Ana sürüm: `emu8086-native` Win95 masaüstü uygulaması, `emu8086_core`, `emu8086-lsp`, `emu8086-mcp` |
| `egui` | Saf Rust (`eframe`/`egui`) | GTK bağımlılığı olmayan çapraz platform arayüz (`crates/emu8086-gui`), `emu8086_core`, `emu8086-lsp` |
| `rune` | Saf Rust (`anomalyco/rune` GPU) | GPU hızlandırmalı arayüz (`crates/emu8086-rune`), `crates/emu8086-smart`, `emu8086_core` |
| **`javascript`** *(bu dal)* | React 19 + Vite + TypeScript | Bağımsız web IDE, sanal aygıtlar ve CLI (`src/`, `tests/`) |

### Dizin Yapısı

| Dizin / Dosya | İçerik |
| :--- | :--- |
| `src/core/` | 8086 assembler, preprocessor, encoder, disassembler, CPU yürütücü ve BIOS/DOS kesmeleri |
| `src/devices/` | Sanal aygıtlar: LED ekran, trafik ışıkları, step motor, robot, termometre, yazıcı, basit I/O ve VGA |
| `src/ui/` | React tabanlı Win95 web IDE, yazmaç, bellek, bayrak ve ekran panelleri |
| `src/cli/` | Komut satırından `.asm` derleme ve çalıştırma aracı (`src/cli/index.ts`) |
| `tests/` | Vitest doğruluk, sanal aygıt ve gerçek `emu8086.exe` oracle parite testleri (`25/25` test geçer) |
| `screenshots/` | Web IDE ekran görüntüsü (`screenshots/web/`) |
| `specs/` | `emu8086 v4.08` tersine mühendislik teknik şartnameleri |

### Ekran Görüntüleri

![Web IDE](screenshots/web/01_web_ide.png)

### Kurulum, Çalıştırma ve Testler

```bash
# Bağımlılıkları kur
npm ci

# Geliştirme sunucusunu başlat (varsayılan port: 4086)
npm run dev

# Vitest test paketini çalıştır (3 dosya, 25 test)
npm test

# TypeScript tip denetimi ve üretim derlemesi
npm run build

# CLI üzerinden bir assembly dosyasını çalıştır
npm run cli -- <dosya.asm>
```
