# Branches / Dallar

[English](#english) | [Türkçe](#türkçe)

RetroProc keeps one user interface per branch so each stack stays
self-contained. `main` is the primary, released stack; the others are
alternative front-ends over the same 8086 core and are not released.

---

## English

| Branch | UI / Stack | Contents |
| :--- | :--- | :--- |
| **`main`** *(primary, released)* | Native Rust + GTK3/Cairo | `retroproc` Win95 desktop app, `retroproc_core`, `retroproc-lsp`, MCP server (`mcp/`) |
| `egui` | Pure Rust (`eframe`/`egui`) | Cross-platform desktop IDE without GTK dependencies (`crates/emu8086-gui`), `emu8086_core`, `emu8086-lsp` |
| `rune` | Pure Rust (`anomalyco/rune` GPU) | GPU-rendered IDE (`crates/emu8086-rune`), `crates/emu8086-smart`, `emu8086_core` |
| `javascript` | React 19 + Vite + TypeScript | Standalone web IDE, virtual devices, and CLI (`src/`, `tests/`) |

---

## Türkçe

| Dal | Arayüz / Teknoloji | İçerik |
| :--- | :--- | :--- |
| **`main`** *(ana, yayınlanan)* | Native Rust + GTK3/Cairo | `retroproc` Win95 masaüstü uygulaması, `retroproc_core`, `retroproc-lsp`, MCP server (`mcp/`) |
| `egui` | Saf Rust (`eframe`/`egui`) | GTK bağımlılığı olmayan çapraz platform arayüz (`crates/emu8086-gui`), `emu8086_core`, `emu8086-lsp` |
| `rune` | Saf Rust (`anomalyco/rune` GPU) | GPU hızlandırmalı arayüz (`crates/emu8086-rune`), `crates/emu8086-smart`, `emu8086_core` |
| `javascript` | React 19 + Vite + TypeScript | Bağımsız web IDE, sanal aygıtlar ve CLI (`src/`, `tests/`) |
