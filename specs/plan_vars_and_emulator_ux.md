# `emu8086-native` Vars & Emülatör Pencereleri RE Bulguları ve Geliştirme Planı

Bu doküman, gerçek `emu8086.exe v4.08` ikili dosyası üzerinde yapılan tersine mühendislik (RE) analizini, mevcut `emu8086-native` (`src-tauri/src/`) GUI ve assembler denetim bulgularını ve tüm emülatör pencereleri için 2 fazlı geliştirme planını kayıt altına alır.

> **Durum (18 Aralık 2026, v0.1.9 koduna göre denetlendi):** Faz 1 bitti. Faz 2'de kalanlar 4. bölümde işaretli.
> `[x]` yapıldı · `[~]` kısmen, eksiği satırda yazıyor · `[ ]` yapılmadı

---

## 1. Gerçek `emu8086.exe v4.08` Tersine Mühendislik Bulguları

Kaynak ikili: `emu8086.exe` (PE32 x86, VB6 native, SHA-256: `dba99f7c8795df28be4b153f8e979b0c572ef825d8b70fb779609f8303a055e9`).

### 1.1 `frmVars` Kontrol Ağacı ve Yapısı
- **Konum:** `GuiTable[17]` @ `0x0045d354`, `ObjectInfo` @ `0x0042053c`, fonksiyon aralığı `0x005b3a30..0x005b6f60` *(Kanıtlar: `ev_5aec04b55be28371a8f3352d1de26682c72409107fb9366883fc6fb289438a5c`, `ev_b32f750e27afff15f8dede814b6e38ad6a9f040f1b3b53e8861af610c9c198d3`, `ev_78dfe1f23e16f2d652b7f7e8307a11b0ee225ba3262fea2039499b2a5ee04889`)*.
- **10 Kontrol:**
  - Üst `Frame1` araç çubuğu:
    - `Label2` (`size:`) + `comboSize`: **`byte`, `word`, `dword`, `qword`, `tword`**
    - `Label1` (`elements:`) + `txtElements` (dizi/buffer eleman sayısı)
    - `cmdEdit` (`edit` düğmesi)
    - `Label3` (`show as:`) + `comboNumSystem`: **`hex`, `bin`, `octal`, `signed`, `unsigned`, `ascii`**
  - Alt `listVars` (`Terminal` fontlu, yatay ve dikey kaydırmalı `ListBox`).
  - Pencere konumu ve `VAR_FONT_FACE` / `VAR_FONT_SIZE` ayarları `mWinState` ve `emu8086.ini` üzerinden kalıcı saklanır.

### 1.2 Değişken Başına (`Per-Variable`) Durum Modeli ve Biçimlendirme (`mSYMBOL_TABLE`)
- **Konum:** `mSYMBOL_TABLE` (`0x005aa2b0..0x005ac420`), `0x006215d0` adresinde değişken başına **16-byte** durum dizisi *(Kanıtlar: `ev_c1c35fafcb940ef88d4f710a224c4e595caa09b73b7741efab4e6f7e8ee5cc7c`, `ev_47b89ccc08fb7b3b5b1592d9163998e606a74411bbbd5aa224a0a3c7ce20e216`, `ev_222b124ed752277da12ef59e245a914f75de54b804b393c890361b0ff29ddb8b`)*.
- **Sembol Filtreleme (`0x005aa7a9`):** `.symbol` kayıtlarından yalnızca `VAR` türündekileri alır; `TMP` ve `_LOC` geçici sembollerini (ve `EQU`/`LABEL`/`PROC`/`SEGMENT` kayıtlarını) dışlar.
- **Bağımsız Satır Ayarı:** Her değişken kendi `size`, `elements` ve `show as` modunu taşır; satır seçildiğinde (`show_value_properties` @ `0x005b6690`) üstteki `comboSize`, `txtElements` ve `comboNumSystem` o satıra göre senkronlanır.
- **`Show as` Modları (`0..5`):**
  - `0` (`hex`): Başına `0` ve sonuna `h` ekler (`0ABCDh`).
  - `1` (`bin`): Sonuna `b` ekler.
  - `2` (`octal`): Sonuna `o` ekler.
  - `3` (`signed`): İşaretli ondalık.
  - `4` (`unsigned`): İşaretsiz ondalık.
  - `5` (`ascii`): `0` baytı için `NULL`, yazdırılabilir karakterler için tek tırnaklı (`'a', 's', ...`).
- **Orijinalin Kısıtı (`0x005abd20`):** `dword`, `qword` ve `tword` (>2 byte) boyutlarında yalnızca `hex` ve `bin` gösterilir; diğer tabanlarda `NOT SUPPORTED YET` yazar ve 2 byte üstü değişkenler düzenlenemez. (Bizim Rust implementasyonumuzda 32/64-bit tam sayı ve IEEE-754 float gösterimi/düzenlemesi de desteklenecektir.)

### 1.3 Düzenleme Akışı (`frmEditVariable`)
- **Konum:** `frmVars::listVars_DblClick` @ `0x005b47e0`, `frmEditVariable` (`GuiTable[20]` @ `0x0045b784`, `sub_5c4f70`) *(Kanıtlar: `ev_39210c082613ba149dcc279f2a6e665c6f217c59cabd0b0b6d702eabb72106bf`, `ev_86d84dfa7b6adf2b37b9dc183b5037e15de223adba41b0750c82d5e66138ecce`, `ev_a097adce50c8ca5fc7014f8116ae01fc3322b7f6b29ddc7d81c1d5c46f4dfcd8`)*.
- `listVars` çift tık veya `cmdEdit` tıkı mevcut biçimlendirilmiş değeri modal `edit variable or buffer` penceresine (`txtValue`) yükler.
- Onay (`cmdOK`) anında virgülle ayrılmış elemanları böler; `NULL` -> `0`, karakter/string ve sayısal ifadeleri değerlendirir; aralık denetimi (`the value is out of the byte range:`, `cannot compute the expression!`) yaparak sırayla emüle edilen RAM'e yazar.

### 1.4 Kardeş Emülatör Pencereleri
- **`frmEmulation`:** Üst execution bar + `step delay ms` slider, 3 sütunlu gövde (`Registers` [tek `H`/`L` kutuları, `DEC` ve `...` kalabalığı yok] | 1-byte `Memory List` [`07100: B8 184 ╕`, aktif komut sarı] | `Disassembled Machine Code` [salt mnemonic]), alt 8'li araç şeridi (`screen | source | reset | aux | vars | debug | stack | flags`).
- **`frmExtendedViewer` (`GuiTable[18]` @ `0x00462dfc`):** `comboRegisterName` (`AX..ES`) + `MEM: txtMemSegment:txtMemOffset` + `optByte`/`optWord` ile çift yönlü canlı `HEX`/`BIN`/`OCT`/`SGN`/`UNS`/`ASCII` görüntüleme ve düzenleme.
- **`frmMemory`:** `optList` (1-byte liste) ve `optTable` (16x16 matris + `txtMicroEdit` yerinde düzenleme) modları.

---

## 2. Plan Yazıldığında Saptanan `emu8086-native` (`src-tauri/src/`) Sorunları

> 7 Aralık 2026 tarihli başlangıç kaydıdır; bugünkü durum değildir. Dosya bağlantılarındaki satır numaraları o günkü koda aittir.

### 2.1 `Vars` & Assembler Hataları
- **UI Eksikleri ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L210-L237), [L683-L705](../src-tauri/src/gui/aux_windows.rs#L683-L705)):**
  - Salt okunur `GtkTextView` metni basıyor; satır seçimi, çift tık düzenleme, sağ tık menüsü, `Show as` ve `Elements` kontrolü yok (`assembler/mod.rs` içindeki `sym.elements` tamamen yok sayılıp sadece `[0]` okunuyor).
  - Her `refresh_all()` çağrısında `set_text_view_text` buffer'ı sıfırladığı için scroll konumu ve seçim kayboluyor.
- **Kritik Buglar:**
  1. `EQU` sabitlerini bellek adresi sanıp `cpu.read_mem16(sym.segment, sym.offset)` ile rastgele RAM okuyor ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L688-L695)).
  2. `arr: db 1, 2, 3` şeklinde iki nokta üst üsteli veri tanımları `kind = "label"` kaldığı için `Vars`'ta hiç görünmüyor ([assembler/mod.rs](../src-tauri/src/assembler/mod.rs#L1172-L1206)).
  3. `DD` (4 byte) değişkenler `WORD` (2 byte) olarak kırpılıyor ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L691)); `DQ`/`DT` veri direktifleri eksik.
  4. `ORG`suz `.COM` programlarında sembol offsetleri `0x0100` yükleme adresiyle hizalanmıyor.

### 2.2 Diğer Emülatör Pencerelerindeki Tutarsızlıklar
- **`frm_emulation` ([frm_emulation.rs](../src-tauri/src/gui/frm_emulation.rs)):** 3 sütun yerine 2 sütun; `Disassembly` `CS:IP`'yi otomatik takip etmiyor (24 satır sabit, scroll yok); klavye kısayolları (`F6`–`F9`, `Ctrl+F2`) bağlı değil; `Registers`'da 13 `...` butonu + `Apply Regs` kalabalığı var; `changed_regs` vurgulanmıyor.
- **`Extended Viewer` ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L329-L363)):** Düzenlenebilir görünüyor ama ölü snapshot (ne yazıyor ne adımda güncelleniyor).
- **`Memory` ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L238-L328)):** Sabit 256 byte metin; `List`/`Table` modu, 1 MB scroll, arama ve hücre içi düzenleme yok.
- **`Stack` ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs#L979-L1072)):** Sabit 16 word, scroll yok, `cpu.stack_annotations` gösterilmiyor.
- **`Screen` & Aygıtlar ([frm_screen.rs](../src-tauri/src/gui/frm_screen.rs), [device_windows.rs](../src-tauri/src/gui/device_windows.rs)):** `Font Size` ölçeklemesi çizimde kullanılmıyor, `cursor_blink` statik, DOS `07h` rengi çok sönük; `#start=...#` aygıt penceresini otomatik açmıyor; cihazlarda canlı bit şeridi yok; `Thermometer` durum çubuğu ile kanvas çelişebiliyor.
- **Ortak Tema & Ergonomi ([win95_theme.rs](../src-tauri/src/gui/win95_theme.rs)):** 4 farklı tablo başlığı stili, çoğu giriş kutusunda `Enter` (`activate`) eksik, `toggle_maximize` sabit `1540x900` kullanıyor.

---

## 3. Tutarlı Arayüz Mimarisi

```mermaid
flowchart TD
    subgraph Theme["Ortak Win95 Inspector Standardı (win95_theme.rs)"]
        H["Tek Tip Başlık & Araç Şeridi (Sunken Frame, Enter/Esc Bağlı)"]
        T["Cairo Sanal Tablo Motoru (18px satır, Bevel Sütun Başlığı, Scroll, Seçim)"]
        D["Değişen Değer Vurgusu (Son adımda değişen: Sarı/Kırmızı vurgu)"]
        X["Çapraz Pencere Bağlantısı (Sağ tık / Kısayol -> Memory, Extended Viewer, Watch)"]
    end

    subgraph Emu["frmEmulation (Ana Pencere)"]
        R["Registers (H/L kompakt, Enter ile anında yazma, Çift tık -> Extended Viewer)"]
        ML["Orta Sütun: Canlı 1-Byte Memory List (Physical: HEX DEC ASCII + sarı komut dilimi)"]
        DA["Disassembly (Otomatik CS:IP takibi + Scroll + F6/F7/F8/F9)"]
        BB["Alt Şerit: screen | source | reset | aux | vars | debug | stack | flags"]
    end

    subgraph Inspectors["Yenilenen Yardımcı Pencereler"]
        V["Vars: Per-Variable Size/Elements/Show-As + Akıllı Varsayılan + İfade/Sıra/Adres Editörü"]
        M["Memory: List & 16x16 Hücre İçi Düzenlenebilir Table Modu + Sembol/Değişken Atlama"]
        S["Stack: Kaydırılabilir LIFO + cpu.stack_annotations (PUSH/CALL kaynağı) + Çift tık düzenle"]
        EV["Extended Viewer: Canlı çift yönlü Reg + MEM(SEG:OFF) HEX/BIN/OCT/SGN/UNS/ASCII"]
    end

    Theme --> Emu
    Theme --> Inspectors
    V <-->|"Show in Memory / Watch"| M
    V <-->|"Extended Inspect"| EV
    R <--> EV
```

---

## 4. Geliştirme Planı (Yapılacaklar Listesi)

### Faz 1: Assembler & Akıllı `Vars` Penceresi + Canlı `Extended Viewer`

#### 1.1 Assembler Değişken & İpucu Çıkarımı ([types.rs](../src-tauri/src/types.rs), [assembler/mod.rs](../src-tauri/src/assembler/mod.rs))
- [x] `arr: db 1, 2, 3` (iki nokta üst üsteli veri tanımları) `label` yerine `var` olarak kaydedilsin ve `size`/`elements` bilgisini korusun.
- [x] `DQ` (8 byte) ve `DT` (10 byte) veri direktifleri eklensin.
- [x] `ORG`suz `.COM` dosyalarında sembol offsetlerinin `0x0100` yükleme adresiyle hizalanması düzeltilsin.
- [x] `EQU` sabitleri RAM'den rastgele bayt okumasın (`Vars`'ta varsayılan gizli, isteğe bağlı `Show EQU` filtresiyle salt-değer gösterilsin).
- [x] `SymbolEntry` içine derleme zamanı kaynak literalinden türetilen `VarFormatHint` (`Ascii`/`String`, `Hex`, `Signed`, `Bin`, `Unsigned`) eklensin.

#### 1.2 Akıllı `Per-Variable` `Vars` Penceresi ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs))
- [x] **Değişken Başına Durum & Akıllı Varsayılan Algılama (`user_overridden` kilidiyle):** — *`[Auto]`, sağ tık menüsünde "Auto-Detect Format" oldu.*
  - Örnek çalışma senaryosu hedefleri:
    - `SAYI (DW)` → `WORD[1]`, `unsigned` (`51827`)
    - `BASAMAKLAR (DW)` → `WORD[5]`, `unsigned` (`5, 1, 8, 2, 7`)
    - `TERS (DW)` → `WORD[5]`, `unsigned` (`7, 2, 8, 1, 5`)
    - `CARPIM (DW)` → `WORD[1]`, `unsigned` (`560`)
    - `ASCII (DB)` → İsim (`ASCII/STR/MSG/TXT/BUF/CHAR/METIN/YAZI`) veya yazdırılabilir ASCII bayt (`0x20..0x7E`) sezgisiyle otomatik `ascii`/`string` formatında ve `5` eleman olarak görünsün (`"51827"` / `'5', '1', '8', '2', '7'`).
  - Kullanıcı tür, eleman sayısı, format veya adres değiştirdiğinde `user_overridden = true` ile kilitlensin; `[Auto]` düğmesiyle otomatik algılamaya geri dönebilsin.
- [x] **Üst Araç Şeridi:** — *Sadeleştirildi: şeritte `Show as`, `Size`, `Elems`, `+ Watch` ve `Filter` kaldı; diğerleri sağ tık menüsünde ve kısayollarda.*
  - `Size:` (`byte | word | dword | qword | float32`)
  - `Elements:` (`-` / `[N]` / `+`)
  - `Show as:` (`unsigned | signed | hex | ascii | string | bin | octal`)
  - `[Edit]`, `[Auto]`, `[▲]` `[▼]` (satır sırası taşıma / `Alt+↑/↓`), `[+ Watch]` (özel adres/ifade/boyut izleme, örn. `DS:0200h`), `[-> Mem]`, `Filter...`.
- [x] **Değer, Tür ve Yer (Adres) Düzenleme (`edit variable or buffer` modalı):**
  - Çift tık / `Enter` / `[Edit]` ile açılsın; virgüllü diziler, stringler (`"51827"`), karakterler (`'5'`), hex/bin/signed sayılar ve matematik ifadelerini (`10+5`) RAM'e yazsın.
  - Aynı diyalogdan değişkenin izlediği `SEG:OFF` yeri de değiştirilebilsin.
- [x] **Cairo Sanal Tablo & Alt Çoklu-Taban Önizleme Çubuğu:** — *Değişen satır vurgusu 1 saniye sonra söner.*
  - Sütunlar: `Name` | `Seg:Off` | `Type` (`DW[5]`, `DB[5]`) | `Value`.
  - Son adımda belleği değişen değişken satırı sarı/kırmızı vurguyla parlasın.
  - Alt durum çubuğunda seçili değişkenin tüm taban karşılıkları (`UNS`, `SGN`, `HEX`, `BIN`, `STR/ASCII`) anlık gösterilsin.
- [x] **Çapraz Bağlantılar & Kısayollar:**
  - `Space`: Seçili satırın `Show as` formatını döndür.
  - `M` / `[-> Mem]`: `frmMemory` penceresini o değişkenin `SEG:OFF` adresine odakla.
  - `E`: Canlı `Extended Viewer` penceresini o değişkenin adresiyle aç.
  - `W`: `cpu.watchpoints` üzerinden yazma kesme noktası (`Break on Write`) aç/kapat.

#### 1.3 Canlı Çift Yönlü `Extended Viewer` ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs))
- [x] `AX..ES` yazmaçları + `MEM: SEG:OFF` seçicisi + `Byte`/`Word` modu.
- [x] `Hex`, `Unsigned`, `Signed`, `Octal`, `Binary`, `ASCII` kutularında `Enter` ile CPU/RAM'e canlı yazma ve her CPU adımında otomatik yenilenme.

---

### Faz 2: Tüm Emülatör Pencerelerinde Tutarlı Tasarım & Ergonomi

#### 2.1 Ortak Pencere, Tema & Kısayol Standardı ([win95_theme.rs](../src-tauri/src/gui/win95_theme.rs), [gtk_ffi.rs](../src-tauri/src/gui/gtk_ffi.rs))
- [~] **Tutarlı başlık & çerçeve:** Tüm yardımcı pencerelerde tek tip başlık formatı, tüm Cairo çizim alanlarında `.win95-sunken` çerçeve, tüm pencerelerde ortak `.win95-status` alt durum çubuğu. — *`Memory`, `Extended Viewer` ve `Flags` pencerelerinde `.win95-status` çubuğu yok.*
- [~] **Ortak Cairo tablo stili:** `Vars`, `Memory`, `Stack`, `Disassembly`, `OrigCode` pencerelerinde aynı `18px` satır yüksekliği, Win95 bevel sütun başlığı, tek tip zebra çizgisi ve tutarlı aktif/seçili satır rengi (`#000080` navy seçili, `#FFFFA0` aktif IP, açık sarı/kırmızı değişen değer). — *`18px` satır ve zebra ortak; `Memory List` ile `OrigCode` sütun başlıksız, `Memory` değişen baytı renklendirmiyor.*
- [x] **Akıllı Maximize:** `toggle_maximize` içindeki sabit `1540x900` boyutunu mevcut monitör geometrisine göre dinamik yapmak. — *`gtk_window_maximize` kullanılıyor.*
- [~] **Her giriş kutusunda `Enter`:** `activate` sinyalini tüm `SEG:OFF`, `Hex`, `Condition`, `Find/Goto`, `CLI Args` ve `Base Convertor` kutularına bağlamak. — *`Base Convertor` kutuları eksik.*

#### 2.2 Ana Emülatör Penceresi ([frm_emulation.rs](../src-tauri/src/gui/frm_emulation.rs))
- [~] **Gerçek 3 Sütunlu Yerleşim:** `Registers` | **Canlı 1-Byte Memory List** (`07100: B8 184 ╕`, aktif komut baytları sarı vurgulu, tıklayınca RAM düzenleme) | `Disassembly` (tekrarlanan hex bayt sütunu olmadan tam okunaklı mnemonic'ler). — *3 sütun ve sarı komut dilimi var; orta sütuna tıklayıp RAM düzenleme yok, `Disassembly` hex bayt sütununu hâlâ gösteriyor.*
- [x] **Klavye Kısayolları:** `F8` (Single Step), `F7` (Step Over), `F9` (Run/Stop), `F6` (Step Back), `Ctrl+F2` (Reset), `F2` (Breakpoint).
- [~] **`Registers` Temizliği & Canlı Vurgu:** — *`H`/`L` başlıkları, `Enter` ile yazma, çift tık ve 1 saniyelik vurgu var; odak çıkınca yazma yok.*
  - `AX..DX` üstüne `H` ve `L` sütun başlıkları eklemek.
  - 13 adet `...` butonunu ve `Apply Regs` butonunu kaldırıp: kutuda `Enter` veya odak çıkınca anında yazmak, kutuya çift tıklayınca o yazmaçla `Extended Viewer` açmak.
  - `StepResult::changed_regs` ile son adımda değişen yazmaç kutularını sarı/kırmızı çerçeveyle vurgulamak.
- [x] **`Disassembly` Kaydırma & Auto-Follow:** Mouse-wheel ile sınırsız yukarı/aşağı kaydırma + her `Step` / `Step Back` / `Reset` sonrası `CS:IP`'yi otomatik görünür alana ortalama.
- [x] **Alt Yardımcı Bar:** `screen | source | reset | alu | vars | debug | stack | flags` butonlarını gerçek `emu8086` gibi alt şeritte toplu ve okunaklı tutmak. — *"Quick View" şeridi: `Screen | Flags | Stack | Vars | Memory | Source`. `ALU` ve `Debug`, `Inspect` menüsünde.*

#### 2.3 `Memory` Penceresi ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs))
- [x] **`List` / `Table` Mod Seçicisi:**
  - `List` modu: Gerçek `emu8086` 1-byte listesi (`07100: B8 184 ╕`).
  - `Table` modu: 16x16 Hex + ASCII Cairo ızgarası (`offset: 00..0F` sütun başlıklarıyla).
- [~] **1 MB Boyunca Kaydırma:** Sabit 256 byte sınırını kaldırıp mouse-wheel / scrollbar / `PgUp`-`PgDn` ile `00000h..FFFFFh` arasında kesintisiz gezinti. — *Fare tekeriyle `00000h..FFFFFh` geziliyor; kaydırma çubuğu ve `PgUp`/`PgDn` yok.*
- [~] **Hücre İçi Doğrudan Düzenleme (`micro-edit`):** Herhangi bir hex veya ASCII hücresine tıklayıp doğrudan klavyeyle bayt yazma. — *Hücreye tıklayınca adres ve değer alttaki `Poke Byte` kutusuna geliyor; hücrenin içine yazılamıyor.*
- [~] **Değişken / Adres Atlama & Değişim Vurgusu:** Üst barda tanımlı değişkenlere tek tıkla atlama (`Jump to Var`), `Vars`'tan `[-> Mem]` gelince o değişkenin tüm baytlarını vurgulama ve son adımda değişen RAM baytlarını renklendirme. — *`Vars`'tan `M` ile adrese gidiliyor; `Memory` içinde `Jump to Var`, bayt vurgusu ve değişen bayt rengi yok (`mem_prev_bytes` alanı kullanılmıyor).*

#### 2.4 `Stack` Penceresi ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs))
- [x] **Kaydırılabilir LIFO Tablosu:** Sabit 16 word sınırını kaldırıp `SS:SP` etrafında kaydırılabilir görünüm + `[Center SP]` tuşu. — *`SP` çevresinde ±64 word.*
- [x] **`stack_annotations` Gösterimi:** Çekirdekte zaten kaydedilen `PUSH AX`, `CALL 0124h (ret)`, `INT 21h (ret)` kaynak etiketlerini yeni `Source` sütununda göstermek.
- [x] **Çift Tıkla Word Düzenleme:** Seçili yığın word'üne çift tıklayıp anında yeni değer yazabilme. — *Word, `Extended Viewer` içinde açılıp düzenleniyor.*

#### 2.5 `OrigCode`, `Flags`, `ALU`, `FPU`, `Debug` & `Screen` ([aux_windows.rs](../src-tauri/src/gui/aux_windows.rs), [frm_screen.rs](../src-tauri/src/gui/frm_screen.rs))
- [~] **`OrigCode`:** Aktif çalışan satıra otomatik scroll (`auto-follow`). — *Aktif satır vurgulanıyor ama görünür alana kaydırılmıyor.*
- [x] **`Flags`:** Son adımda değişen bayrakların (`CF`, `ZF`, `SF`, `OF`, `PF`, `AF`) renk vurgusu + gerçek `emu8086` checkbox çerçeve kontrastı.
- [x] **`Screen`:** Çalışmayan `Font Size` ölçeklemesini `on_screen_draw`'a bağlamak, imleç yanıp sönmesini (`cursor_blink`) zamanlayıcıya bağlamak ve DOS `07h` varsayılan metin rengini `#C0C0C0` kontrastına yükseltmek.
- [~] **`Base Convertor`:** `Calculator` gibi `changed` sinyaliyle canlı güncelleme + `Signed`/`Octal`/`ASCII` kutularının da düzenlenebilir olması. — *`Apply Hex`, `Apply Dec` ve bit kutuları çalışıyor; canlı güncelleme yok, `Signed`/`Octal`/`ASCII` yalnız gösteriliyor.*

#### 2.6 Sanal Aygıtlar ([device_windows.rs](../src-tauri/src/gui/device_windows.rs), [gui/mod.rs](../src-tauri/src/gui/mod.rs))
- [x] **`#start=...#` Otomatik Pencere Açma:** Derleme/emülasyon başlarken veya porta ilk `IN`/`OUT` yapıldığında ilgili cihaz penceresini (`LED_Display`, `Traffic_Lights`, `Stepper_motor`, `Thermometer`, `Robot` vb.) otomatik açmak.
- [x] **Canlı Binary Port Bit Şeridi:** `Traffic_Lights`, `Stepper_motor`, `Robot`, `LED_Display` pencerelerine gerçek `emu8086`'daki gibi `76543210` (mavi `0` / kırmızı `1`) bit göstergesi eklemek.
- [x] **`Thermometer` Senkronizasyonu:** Kanvas ve durum çubuğundaki sıcaklık/ısıtıcı (`HEATER ON/OFF`) bilgisinin her zaman birebir eşleşmesi.
