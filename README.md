# RetroProc

> Open-source, native-Linux 8086 assembler, emulator and IDE — a Win95-style desktop app in Rust, closely compatible with `emu8086 v4.08`.

**▶ Try it in your browser, no install: <https://emirberasoguk.github.io/RetroProc/>** — a standalone web edition of the IDE (lighter than the desktop app below).

**Install on Linux (one line):**

```bash
curl -fsSL https://github.com/emirberasoguk/retroproc/releases/latest/download/install-linux.sh | bash
```

**Download the latest release:**

| System | File |
| :--- | :--- |
| Windows 10 / 11 | [Installer (.exe)](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-setup.exe) · [Portable (.zip)](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-portable.zip) |
| macOS (Apple Silicon) | [.dmg](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-macos-arm64.dmg) |
| Ubuntu, Debian, Linux Mint, Pop!_OS | [.deb](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.deb) |
| Fedora, RHEL, Rocky, AlmaLinux | [.rpm](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm) |
| openSUSE Tumbleweed, Leap | [.rpm](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm) |
| Arch, CachyOS, Manjaro, other Linux | [.tar.gz](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.tar.gz) |

![Stepping through an 8086 program in RetroProc, then stepping back](docs/images/demo.gif)

[English](#english) | [Türkçe](#türkçe)

---

## English

RetroProc is a Win95-style assembler, emulator and IDE for microprocessors (formerly `emu8086-native`). It starts with the 8086; more processors are planned. Today it is a closely `emu8086 v4.08`-compatible 8086/80186/8087 assembler, disassembler, CPU emulator, virtual hardware devices, LSP server, and MCP toolkit; many programs assemble to byte-identical output (see [Verified Parity & Quality](#verified-parity--quality) for what is checked, and where it diverges on purpose). This `main` branch holds the native Rust GTK3/Cairo Win95 desktop application.

The interface and the built-in help are available in Turkish and English; choose the language in Options or View > Language (a restart applies it).

This `main` branch is the primary, released stack. Three alternative
front-ends live on their own branches (`egui`, `rune`, `javascript`); see
[docs/branches.md](docs/branches.md).

### Repository Structure (`main`)

| Path | Contents | Status |
| :--- | :--- | :--- |
| `app/` | Native Rust (`retroproc_core` + `retroproc` GTK3/Cairo Win95 multi-window app and CLI) | Active core. |
| `crates/lsp/` | Pure-Rust 8086 language server (LSP 3.17) | Active component. |
| `crates/editor/` | UI-independent editor core: undo tree, tabs, commands, code history, LSP client | Active component. |
| `crates/dap/` | Debug Adapter Protocol server for Neovim and other DAP clients | Included in every release package. |
| `packaging/vscode/` | VS Code extension that starts `retroproc-lsp` and `retroproc-dap` | Built from source; see its README. |
| `mcp/` | Python MCP server, course/assignment linter, and `emu8086.exe` oracle tools | Active toolkit. |
| `docs/specs/` | Reverse-engineering specifications for `emu8086.exe`, `diasm.dll`, `MicroAsm.dll`, `BIOS_ROM`, `INT_VECT`, and VB6 forms; feature plans (`plan_*.md`) | Reference docs. |
| `docs/neovim-lsp-dap.lua` | Neovim LSP + DAP configuration | Setup example. |
| `docs/screenshots/` | Native GTK3/Win95 window verification screenshots | Visual reference. |
| `packaging/native/`, `packaging/lsp/` | Linux/Windows/macOS GTK3 and LSP packaging files | Active distribution configs. |

### Verified Parity & Quality

- **Official `emu8086 v4.08` Examples (`examples/*.asm`):** **83 / 84** examples assemble cleanly in `retroproc` (the single remaining file is `fasm_compatibility.asm`, which uses FASM syntax and also fails in the original `emu8086.exe` integrated assembler).
- **Bit-for-Bit Oracle Verification:** `bin2dec.asm`, `writebin.asm`, `datefile.asm`, `double_word.asm`, `int21.asm`, `float.asm`, `calc.asm`, `hello.asm`, `sort.asm`, `hi-world.com`, and `test_seg.exe` match `emu8086.exe v4.08` byte for byte.
- **Tests:** all 287 Rust tests pass (`cargo test --workspace`); CI runs them on Linux, Windows and macOS.
- **Intended divergence:** where `emu8086 v4.08` contradicts real 8086 behaviour, RetroProc follows the chip, not the original; a few original-only bugs are deliberately not reproduced. So "compatible" means the assembler and the common programs match byte for byte, not that every original quirk is copied.

### Editor and Debugger

| Key | What it does |
| :--- | :--- |
| `F5` | Compiles and loads the program. While it is open and unchanged, runs it or goes on. |
| `F9`, `Shift+F9` | Breakpoint on the line; with a condition such as `CX == 0` (in the emulator window, `F9` runs and stops) |
| `F8`, `F10`, `Shift+F8` | Steps into a call, over it, or out of it |
| `F6` | Pauses a running program (in the emulator window: steps back) |
| `F2` | Renames a label or variable everywhere while you type |
| `F12`, `Shift+F12` | Goes to the definition; marks all uses |
| `Alt+Shift+F` | Formats the code: columns, spacing, letter case, labels and empty lines. The program keeps its bytes. |
| `Alt+Enter` | Quick fix for the line, such as adding `BYTE PTR` |
| `Ctrl+K` | Comments or uncomments the selected lines |
| `Ctrl+P`, `Ctrl+Shift+F` | Opens a file by name; searches in all files |
| `Ctrl+Shift+M` | Problems: errors, and warnings for common 8086 mistakes such as a missing `RET` or `$` |

Type a snippet word such as `com`, `forcx` or `print9` on an empty line and press `Tab`; **Edit > Insert Snippet...** lists them all. Shortcuts can be changed under **View > Keyboard Shortcuts...**.

The **Welcome** window opens at startup, with a tutorial that goes on when you have really done each step; both are also in the **Help** menu. When a program uses the port of a virtual device, a line under the editor offers to open its window.

**View > Customize Buttons and Areas**, or a right click on a toolbar, chooses which buttons and areas the main window and the emulator show.

Hints at line ends show number conversions and what an `INT` does; **View > Hints at Line Ends On/Off** hides them. The **View** menu also has the listing with addresses and bytes, and the symbol table. On closing you choose which changed files to save, and the editor asks when another program changes an open file.

### Code History (F4)

Press **F4** or the **History** button to see how the code in the active tab was written.

- **Live:** follows the code while you type. Untick it, press Play or drag the slider to replay the session at 1x to 16x.
- **Pasted** text is marked orange: Ctrl+V, the context menu and middle-click. The mark survives undo, cut and editor commands.
- **Likely pasted** text is marked yellow: large blocks that arrive at once without a paste, and typing faster than a person can manage. This is an estimate, not proof.
- **Export JSON** writes every edit with its time, position and kind.

History is kept per file and comes back when you reopen the file (the 50 most recent files). **Open JSON** loads an exported history. Text that was already in a file when you opened it is shown as "there at the start".

### Screenshots

![Main Editor Window](docs/screenshots/native_win95/01_frmMain.png)
![Emulator Window](docs/screenshots/native_win95/02_frmEmulation.png)
![Screen Window](docs/screenshots/native_win95/03_frmScreen.png)
![Variables Window](docs/screenshots/native_win95/13_frmVars.png)
![Code History Window](docs/screenshots/native_win95/16_frmCodeHistory.png)
![ASCII Table](docs/screenshots/native_win95/17_ASCII_Table.png)

On first launch the app asks which folder to keep your programs in (default: `Documents/emu8086`); you can change it later under Options > Projects folder.

### Installation (by OS and Distribution)

Prebuilt installers and archives are published on [GitHub Releases](https://github.com/emirberasoguk/retroproc/releases/latest). Every package includes **`retroproc`** (GTK3/Cairo Win95 GUI + CLI), **`retroproc-lsp`** and **`retroproc-dap`** (debug adapter).

#### Windows 10 / 11 (x86_64)

No external dependencies (GTK, MSYS2, etc.) are required; all DLLs, themes, and schemas are bundled.

**Option 1: Installer (Recommended)**
1. Download **[`retroproc-windows-x86_64-setup.exe`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-setup.exe)** from Releases.
2. Run the installer (if Windows SmartScreen prompts, choose *More info → Run anyway*).
3. Launch **RetroProc** from the Start Menu or Desktop shortcut.

**Option 2: Portable Archive**
1. Download **[`retroproc-windows-x86_64-portable.zip`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-portable.zip)** and extract it.
2. Run `bin\retroproc.exe` directly.

#### macOS (Apple Silicon — M1 / M2 / M3 / M4)

All GTK3/Cairo `.dylib` libraries are bundled inside the `.app` package; Homebrew is not required.

1. Download and open **[`retroproc-macos-arm64.dmg`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-macos-arm64.dmg)** from Releases.
2. Drag **`retroproc.app`** into **Applications**.
3. Since the app is not notarized with an Apple Developer certificate, clear the quarantine flag once if Gatekeeper blocks launch:
   ```bash
   xattr -cr /Applications/retroproc.app
   ```
4. Open **RetroProc** from Applications.

#### Ubuntu / Debian / Linux Mint / Pop!_OS (`.deb`)

1. Download **[`retroproc-linux-x86_64.deb`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.deb)** from Releases.
2. Install via `apt` (resolves GTK3 dependencies automatically):
   ```bash
   sudo apt update
   sudo apt install ./retroproc-linux-x86_64.deb
   ```
3. Launch **RetroProc** from your application menu or run `retroproc`.

#### Fedora / RHEL / Rocky / AlmaLinux (`.rpm`)

1. Download **[`retroproc-linux-x86_64.rpm`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm)** from Releases.
2. Install via `dnf` (installs `gtk3` and `cairo` automatically):
   ```bash
   sudo dnf install ./retroproc-linux-x86_64.rpm
   ```
3. Launch from your application menu or run `retroproc`.

#### openSUSE Tumbleweed / Leap (`.rpm`)

1. Download **[`retroproc-linux-x86_64.rpm`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm)**.
2. Install via `zypper`:
   ```bash
   sudo zypper install --allow-unsigned-rpm ./retroproc-linux-x86_64.rpm
   ```

#### Arch Linux / CachyOS / Manjaro / EndeavourOS (`PKGBUILD`)

Build and install directly using `packaging/native/PKGBUILD`:

```bash
git clone https://github.com/emirberasoguk/retroproc.git
cd retroproc
makepkg -si -p packaging/native/PKGBUILD
```

Or use the generic `.tar.gz` archive below after installing `sudo pacman -S gtk3 cairo`.

#### Other Linux Distributions (`.tar.gz`)

1. Ensure GTK3 and Cairo runtime libraries are installed (`gtk3` / `libgtk-3-0`).
2. Download and install **[`retroproc-linux-x86_64.tar.gz`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.tar.gz)**:
   ```bash
   tar -xzf retroproc-linux-x86_64.tar.gz
   install -Dm755 retroproc ~/.local/bin/retroproc
   install -Dm755 retroproc-lsp ~/.local/bin/retroproc-lsp
   install -Dm755 retroproc-dap ~/.local/bin/retroproc-dap
   ```
3. Optionally install the desktop launcher and icon:
   ```bash
   install -Dm644 packaging/native/retroproc.svg ~/.local/share/icons/hicolor/scalable/apps/retroproc.svg
   install -Dm644 packaging/native/retroproc.desktop ~/.local/share/applications/retroproc.desktop
   update-desktop-database ~/.local/share/applications
   ```

#### Standalone 8086 Language Server (`retroproc-lsp`)

For 8086 diagnostics and editor support in VS Code, Neovim, Helix, or Zed without the desktop GUI:
- **Linux (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-unknown-linux-musl.tar.gz) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-unknown-linux-musl.tar.gz) (static musl build, zero dependencies)
- **Windows (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-pc-windows-msvc.zip) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-pc-windows-msvc.zip)
- **macOS (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-apple-darwin.tar.gz) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-apple-darwin.tar.gz)

#### Verify Downloads (SHA256)

```bash
sha256sum -c SHA256SUMS-native.txt --ignore-missing
```

### Building from Source & Tests

#### Linux
```bash
# Debian/Ubuntu: sudo apt install libgtk-3-dev libcairo2-dev pkg-config
# Fedora:        sudo dnf install gtk3-devel cairo-devel pkgconf
# Arch/CachyOS:  sudo pacman -S gtk3 cairo pkgconf

cargo test --workspace
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc
```

#### Windows (MSYS2 UCRT64)
```bash
pacman -S mingw-w64-ucrt-x86_64-gtk3 mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-rust mingw-w64-ucrt-x86_64-gcc
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc.exe
```

#### macOS (Homebrew)
```bash
brew install gtk+3 pkg-config
export PKG_CONFIG_PATH="$(brew --prefix)/lib/pkgconfig:$(brew --prefix)/share/pkgconfig"
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc
```

#### Web IDE / TypeScript Version (`javascript` Branch)
Switch to the `javascript` branch (`git checkout javascript`) for the React/Vite web IDE and TypeScript CLI.

#### MCP Server Tests
```bash
python3 mcp/tests/test_engine.py
```

### License

This project is dual-licensed under [AGPL-3.0](LICENSE) or a commercial license; see [LICENSING.md](LICENSING.md). Versions up to v0.2.1 were released under MIT.

---

## Türkçe

RetroProc, mikroişlemciler için Win95 görünümlü bir assembler, emülatör ve IDE'dir (eski adı `emu8086-native`). 8086 ile başlar, başka işlemciler de eklenecek. Bugün `emu8086 v4.08` ile yüksek uyumlu bir 8086/80186/8087 assembler, disassembler, CPU emülatörü, sanal donanım aygıtları, LSP sunucusu ve MCP araç takımı; birçok program baytı baytına aynı çıktıya derlenir (neyin doğrulandığı ve nerede bilerek ayrıştığı için bkz. [Doğrulanmış Parite ve Kalite Durumu](#doğrulanmış-parite-ve-kalite-durumu)). Bu `main` dalı GTK3/Cairo Win95 masaüstü uygulamasını içerir.

**▶ Tarayıcıda kurulumsuz deneyin: <https://emirberasoguk.github.io/RetroProc/>** — IDE'nin bağımsız web sürümü (aşağıdaki masaüstü uygulamasına göre daha hafif).

Arayüz ve yerleşik yardım Türkçe ve İngilizce olarak sunulur; dil Seçenekler'den veya Görünüm > Dil menüsünden seçilir (değişiklik yeniden başlatınca uygulanır).

Bu `main` dalı ana, yayınlanan sürümdür. Üç alternatif arayüz kendi
dallarındadır (`egui`, `rune`, `javascript`); bkz.
[docs/branches.md](docs/branches.md).

### Depo Yapısı (`main`)

| Dizin / Dosya | İçerik | Durum |
| :--- | :--- | :--- |
| `app/` | Native Rust (`retroproc_core` + `retroproc` GTK3/Cairo Win95 çoklu pencere uygulaması ve CLI) | Aktif çekirdek. |
| `crates/lsp/` | Saf Rust 8086 dil sunucusu (LSP 3.17) | Aktif bileşen. |
| `crates/editor/` | Arayüzden bağımsız editör çekirdeği: undo ağacı, sekmeler, komutlar, kod geçmişi, LSP istemcisi | Aktif bileşen. |
| `crates/dap/` | Neovim ve diğer DAP istemcileri için hata ayıklama (DAP) sunucusu | Tüm sürüm paketlerine dahildir. |
| `packaging/vscode/` | `retroproc-lsp` ve `retroproc-dap` sunucularını başlatan VS Code eklentisi | Kaynaktan kurulur; kendi README'sine bakın. |
| `mcp/` | Python tabanlı MCP sunucusu, ders/ödev denetim motoru ve `emu8086.exe` oracle araçları | Aktif araç takımı. |
| `docs/specs/` | `emu8086.exe`, `diasm.dll`, `MicroAsm.dll`, `BIOS_ROM`, `INT_VECT` ve VB6 formları için tersine mühendislik teknik şartnameleri; özellik planları (`plan_*.md`) | Referans dokümantasyon. |
| `docs/neovim-lsp-dap.lua` | Neovim LSP + DAP yapılandırması | Kurulum örneği. |
| `docs/screenshots/` | Native GTK3/Win95 pencere doğrulama görüntüleri | Görsel referans. |
| `packaging/native/`, `packaging/lsp/` | Linux/Windows/macOS GTK3 ve LSP paketleme yapılandırmaları | Aktif dağıtım dosyaları. |

### Doğrulanmış Parite ve Kalite Durumu

- **Resmi `emu8086 v4.08` Örnekleri (`examples/*.asm`):** `retroproc` derleyicisinde **83 / 84** örnek hatasız derlenir (kalan tek dosya FASM sözdizimine özel `fasm_compatibility.asm` olup orijinal `emu8086.exe` entegre derleyicisinde de hata verir).
- **Bit-for-Bit Oracle Doğrulaması:** `bin2dec.asm`, `writebin.asm`, `datefile.asm`, `double_word.asm`, `int21.asm`, `float.asm`, `calc.asm`, `hello.asm`, `sort.asm`, `hi-world.com` ve `test_seg.exe` gerçek `emu8086.exe v4.08` çıktılarıyla baytı baytına eşleşir.
- **Testler:** 287 Rust testinin tamamı geçer (`cargo test --workspace`); CI bunları Linux, Windows ve macOS üzerinde çalıştırır.
- **Bilerek ayrışma:** `emu8086 v4.08` gerçek 8086 davranışıyla çeliştiğinde RetroProc özgünü değil çipi izler; özgüne özel birkaç hata bilerek kopyalanmaz. Yani "uyumlu", assembler ve yaygın programların baytı baytına eşleştiği anlamına gelir; özgünün her tuhaflığının taklit edildiği anlamına gelmez.

### Editör ve Hata Ayıklama

| Tuş | Ne yapar |
| :--- | :--- |
| `F5` | Programı derleyip yükler. Program açıksa ve değişmediyse çalıştırır ya da devam ettirir. |
| `F9`, `Shift+F9` | Satıra kesme noktası koyar; ikincisi `CX == 0` gibi bir koşulla (emülatör penceresinde `F9` çalıştırır ve durdurur) |
| `F8`, `F10`, `Shift+F8` | Çağrının içine girer, üstünden geçer, içinden çıkar |
| `F6` | Çalışan programı duraklatır (emülatör penceresinde bir adım geri gider) |
| `F2` | Etiketi ya da değişkeni siz yazarken her yerde yeniden adlandırır |
| `F12`, `Shift+F12` | Tanıma gider; bütün kullanımları işaretler |
| `Alt+Shift+F` | Kodu biçimlendirir: sütunlar, boşluklar, harf düzeni, etiketler ve boş satırlar. Programın baytları değişmez. |
| `Alt+Enter` | Satır için hızlı düzeltme, örneğin `BYTE PTR` ekleme |
| `Ctrl+K` | Seçili satırları yoruma çevirir ya da yorumdan çıkarır |
| `Ctrl+P`, `Ctrl+Shift+F` | Dosyayı adıyla açar; bütün dosyalarda arar |
| `Ctrl+Shift+M` | Sorunlar: hatalar ve eksik `RET` ya da `$` gibi sık yapılan 8086 yanlışları için uyarılar |

Boş bir satıra `com`, `forcx` ya da `print9` gibi bir şablon adı yazıp `Tab`'a basın; tam liste **Düzen > Hazır Kod Ekle...** menüsündedir. Kısayollar **Görünüm > Klavye Kısayolları...** penceresinden değiştirilir.

Açılışta **Hoş Geldiniz** penceresi gelir; içindeki öğretici, her adımı gerçekten yaptığınızda ilerler. İkisi de **Yardım** menüsündedir. Program bir sanal aygıtın portunu kullanıyorsa editörün altındaki satır o pencereyi açmayı önerir.

**Görünüm > Düğmeleri ve Alanları Özelleştir** ya da araç çubuğuna sağ tık, ana pencerede ve emülatörde hangi düğme ve alanların görüneceğini seçer.

Satır sonu ipuçları sayı dönüşümlerini ve `INT` işlevlerini gösterir; **Görünüm > Satır Sonu İpuçları Aç/Kapat** ile gizlenir. **Görünüm** menüsünde ayrıca adres ve baytları gösteren listeleme ile sembol tablosu vardır. Kapatırken hangi değişmiş dosyaların kaydedileceğini seçersiniz; açık bir dosyayı başka bir program değiştirirse editör sorar.

### Kod Geçmişi (F4)

**F4** tuşu veya **History** düğmesi, etkin sekmedeki kodun nasıl yazıldığını gösterir.

- **Live:** siz yazarken kodu canlı izler. İşareti kaldırın, Play'e basın ya da sürgüyü çekin; yazım süreci 1x-16x hızla yeniden oynar.
- **Pasted** (turuncu): Ctrl+V, sağ tık menüsü ve orta tuşla yapıştırılan metin. İşaret geri alma, kesme ve editör komutlarından sonra da kalır.
- **Likely pasted** (sarı): yapıştırma sinyali olmadan tek seferde gelen büyük bloklar ve insan hızını aşan yazım. Bu bir tahmindir, kanıt değildir.
- **Export JSON:** her değişikliği zamanı, konumu ve türüyle dosyaya yazar.

Geçmiş dosya başına saklanır ve dosya yeniden açıldığında geri gelir (son 50 dosya). **Open JSON** dışa aktarılmış bir geçmişi açar. Dosya açıldığında zaten var olan metin "there at the start" olarak görünür.

### Ekran Görüntüleri

![Ana Editör Penceresi](docs/screenshots/native_win95/01_frmMain.png)
![Emülatör Penceresi](docs/screenshots/native_win95/02_frmEmulation.png)
![Ekran Penceresi](docs/screenshots/native_win95/03_frmScreen.png)
![Değişkenler Penceresi](docs/screenshots/native_win95/13_frmVars.png)
![Kod Geçmişi Penceresi](docs/screenshots/native_win95/16_frmCodeHistory.png)
![ASCII Tablosu](docs/screenshots/native_win95/17_ASCII_Table.png)

Uygulama ilk açılışta programlarınızın hangi klasörde tutulacağını sorar (varsayılan: `Belgeler/emu8086`); sonradan Options > Projects folder bölümünden değiştirebilirsiniz.

### Kurulum (İşletim Sistemi ve Dağıtıma Göre)

Tüm hazır kurulum paketleri [GitHub Releases](https://github.com/emirberasoguk/retroproc/releases/latest) sayfasında yayınlanır. Paketlerin tamamı **`retroproc`** (GTK3/Cairo Win95 arayüzü + CLI), **`retroproc-lsp`** ve **`retroproc-dap`** (hata ayıklama sunucusu) içerir.

#### Windows 10 / 11 (x86_64)

Ekstra hiçbir kütüphane (GTK, MSYS2 vb.) kurmanız gerekmez; tüm DLL, tema ve şema dosyaları paketin içindedir.

**Seçenek 1: Kurulum Sihirbazı (Önerilen)**
1. Releases sayfasından **[`retroproc-windows-x86_64-setup.exe`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-setup.exe)** dosyasını indirin.
2. Dosyayı çalıştırın (Windows SmartScreen uyarısı çıkarsa *Ek bilgi → Yine de çalıştır* seçin).
3. Kurulum bittiğinde Başlat Menüsü veya Masaüstü kısayolundan **RetroProc** uygulamasını açın.

**Seçenek 2: Kurulumsuz Taşınabilir Sürüm (Portable)**
1. **[`retroproc-windows-x86_64-portable.zip`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-windows-x86_64-portable.zip)** dosyasını indirip bir klasöre çıkarın.
2. `bin\retroproc.exe` dosyasını doğrudan çalıştırın.

#### macOS (Apple Silicon — M1 / M2 / M3 / M4)

Tüm GTK3/Cairo `.dylib` dosyaları `.app` paketinin içine gömülüdür; Homebrew kurmanız gerekmez.

1. Releases sayfasından **[`retroproc-macos-arm64.dmg`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-macos-arm64.dmg)** dosyasını indirip açın.
2. **`retroproc.app`** uygulamasını **Applications (Uygulamalar)** klasörüne sürükleyin.
3. Uygulama Apple Developer sertifikasıyla imzalanmadığı için ilk açılışta Gatekeeper engellerse Terminal'de şu komutu bir kez çalıştırın:
   ```bash
   xattr -cr /Applications/retroproc.app
   ```
4. Uygulamalar klasöründen **RetroProc**'i açın.

#### Ubuntu / Debian / Linux Mint / Pop!_OS (`.deb`)

1. Releases sayfasından **[`retroproc-linux-x86_64.deb`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.deb)** dosyasını indirin.
2. Terminalde kurun (`apt` eksik GTK3 bağımlılıklarını otomatik yükler):
   ```bash
   sudo apt update
   sudo apt install ./retroproc-linux-x86_64.deb
   ```
3. Uygulama menüsünden **RetroProc**'i açın veya terminalden `retroproc` yazın.

#### Fedora / RHEL / Rocky / AlmaLinux (`.rpm`)

1. Releases sayfasından **[`retroproc-linux-x86_64.rpm`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm)** dosyasını indirin.
2. Terminalde kurun (`dnf` gereken `gtk3` ve `cairo` paketlerini otomatik kurar):
   ```bash
   sudo dnf install ./retroproc-linux-x86_64.rpm
   ```
3. Uygulama menüsünden veya `retroproc` komutuyla başlatın.

#### openSUSE Tumbleweed / Leap (`.rpm`)

1. **[`retroproc-linux-x86_64.rpm`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.rpm)** dosyasını indirin.
2. Terminalde kurun:
   ```bash
   sudo zypper install --allow-unsigned-rpm ./retroproc-linux-x86_64.rpm
   ```

#### Arch Linux / CachyOS / Manjaro / EndeavourOS (`PKGBUILD`)

Depo içindeki `packaging/native/PKGBUILD` ile doğrudan paket oluşturup kurabilirsiniz:

```bash
git clone https://github.com/emirberasoguk/retroproc.git
cd retroproc
makepkg -si -p packaging/native/PKGBUILD
```

Ya da derlemeden kurmak isterseniz aşağıdaki genel `.tar.gz` yöntemini kullanıp `sudo pacman -S gtk3 cairo` kurmanız yeterlidir.

#### Diğer Tüm Linux Dağıtımları (`.tar.gz`)

1. Sisteminizde GTK3 ve Cairo kütüphanelerinin kurulu olduğundan emin olun (`gtk3` / `libgtk-3-0`).
2. **[`retroproc-linux-x86_64.tar.gz`](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-linux-x86_64.tar.gz)** dosyasını indirip kurun:
   ```bash
   tar -xzf retroproc-linux-x86_64.tar.gz
   install -Dm755 retroproc ~/.local/bin/retroproc
   install -Dm755 retroproc-lsp ~/.local/bin/retroproc-lsp
   install -Dm755 retroproc-dap ~/.local/bin/retroproc-dap
   ```
3. İsteğe bağlı olarak uygulama menüsü kısayolunu ekleyin:
   ```bash
   install -Dm644 packaging/native/retroproc.svg ~/.local/share/icons/hicolor/scalable/apps/retroproc.svg
   install -Dm644 packaging/native/retroproc.desktop ~/.local/share/applications/retroproc.desktop
   update-desktop-database ~/.local/share/applications
   ```

#### Yalnızca 8086 Dil Sunucusu (`retroproc-lsp`)

VS Code, Neovim, Helix veya Zed içinde 8086 sözdizimi/hata denetimi için masaüstü uygulaması olmadan tek başına `retroproc-lsp` indirilebilir:
- **Linux (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-unknown-linux-musl.tar.gz) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-unknown-linux-musl.tar.gz) (statik derleme, bağımlılık yok)
- **Windows (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-pc-windows-msvc.zip) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-pc-windows-msvc.zip)
- **macOS (`x86_64` / `aarch64`):** [x86_64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-x86_64-apple-darwin.tar.gz) · [aarch64](https://github.com/emirberasoguk/RetroProc/releases/latest/download/retroproc-lsp-aarch64-apple-darwin.tar.gz)

#### İndirme Bütünlüğü Doğrulama (SHA256)

```bash
sha256sum -c SHA256SUMS-native.txt --ignore-missing
```

### Kaynaktan Derleme ve Testler

#### Linux
```bash
# Debian/Ubuntu: sudo apt install libgtk-3-dev libcairo2-dev pkg-config
# Fedora:        sudo dnf install gtk3-devel cairo-devel pkgconf
# Arch/CachyOS:  sudo pacman -S gtk3 cairo pkgconf

cargo test --workspace
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc
```

#### Windows (MSYS2 UCRT64)
```bash
pacman -S mingw-w64-ucrt-x86_64-gtk3 mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-rust mingw-w64-ucrt-x86_64-gcc
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc.exe
```

#### macOS (Homebrew)
```bash
brew install gtk+3 pkg-config
export PKG_CONFIG_PATH="$(brew --prefix)/lib/pkgconfig:$(brew --prefix)/share/pkgconfig"
cargo build --release -p retroproc -p retroproc-lsp -p retroproc-dap
./target/release/retroproc
```

#### Web IDE / TypeScript Sürümü (`javascript` Dalı)
Web arayüzü ve TypeScript CLI için `javascript` dalına geçin (`git checkout javascript`).

#### MCP Sunucusu Testleri
```bash
python3 mcp/tests/test_engine.py
```

### Lisans

Bu proje [AGPL-3.0](LICENSE) ya da ticari lisans ile çift lisanslıdır; ayrıntılar [LICENSING.md](LICENSING.md) içinde. v0.2.1 ve öncesi MIT ile yayımlandı.
