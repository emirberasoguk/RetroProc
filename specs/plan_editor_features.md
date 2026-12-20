# `emu8086-native` Editör, IDE ve Kaynak Analizi Özellik Planı

> Aşama 1-4 (2026-12-20) sonrası güncel durum `plan_asamalar.md` dosyasında; buradaki işaretler 2026-12-18 tarihli.

> **Durum (18 Aralık 2026, v0.2.0 koduna göre denetlendi):** Editör çekirdeği, DAP sunucusu ve temel düzenleme araçları `main`'de. Kalanlar 4. ve 5. bölümde.
> **İşaretler:** `[x]` yapıldı · `[~]` kısmen, eksiği satırda yazıyor · `[ ]` yapılmadı
> **Kapsam:** `main` (GTK3/Cairo) editörünü VS Code / Neovim sınıfı bir deneyime taşımak; LSP/DAP entegrasyonu, 8086'ya özel editör zekası ve tersine mühendislik çalışma alanı.
> **İlgili dokümanlar:** [`plan_vars_and_emulator_ux.md`](plan_vars_and_emulator_ux.md) (Vars/emülatör pencereleri), `re_*` (gerçek `emu8086.exe` oracle spesifikasyonları).

---

## 1. Mevcut Durum (v0.2.0, 18 Aralık 2026)

| Alan | Bugünkü durum | Eksik / not |
| :--- | :--- | :--- |
| Editör bileşeni | `GtkTextView` ve satır numarası kenarı ([frm_main.rs](../src-tauri/src/gui/frm_main.rs)); metin ve komut mantığı [`crates/emu8086-editor`](../crates/emu8086-editor/src/lib.rs) içinde | Split, folding yok. Çoklu imleç, blok seçim ve minimap `main` için kapsam dışı (bkz. §9). |
| Sekmeler | Yeni, kapat, değiştir (`Ctrl+Tab`), yerinde yeniden adlandırma, değişiklik işareti (`*`) | Sürükleyip sıralama ve pin yok. |
| Undo/redo | Sekme başına undo ağacı, 500 ms gruplama ([history.rs](../crates/emu8086-editor/src/history.rs)) | Geri alınacak adım yokken menü pasifleşmiyor. |
| Kod geçmişi | `F4`: canlı izleme, oynatma, yapıştırma işaretleri, JSON çıktısı ([recording.rs](../crates/emu8086-editor/src/recording.rs)) | Dosya başına kalıcı (son 50 dosya); JSON geri açılabiliyor. |
| Bul/değiştir | Regex, büyük/küçük harf, tam kelime ([ops.rs](../crates/emu8086-editor/src/ops.rs)) | Seçim içinde arama, önizleme, dosyalarda arama yok. |
| Gezinme | `Ctrl+G`, `F12`, outline (`Ctrl+Shift+O`), komut paleti (`Ctrl+Shift+P`) | Referanslar, geri/ileri geçmişi, quick open yok. |
| Görünüm | Zoom %50–300, kelime kaydırma (`Alt+Z`), sözdizimi renkleri | Font ailesi, satır aralığı ve tema seçimi yok. |
| Klavye | Merkezi komut kaydı ve keymap ([commands.rs](../crates/emu8086-editor/src/commands.rs)) | Kısayol düzenleyici yok. |
| LSP | `emu8086-lsp` süreci başlatılıyor: tamamlama, tanıma git, yeniden adlandırma ([lsp_client.rs](../crates/emu8086-editor/src/lsp_client.rs)) | Hover, referanslar, semantik renkler, inlay hints, code actions arayüze bağlı değil. |
| DAP | `emu8086-dap` (stdio): launch, satır breakpoint'i, step/stepBack, variables, bellek, disassemble ([server.rs](../crates/emu8086-dap/src/server.rs)) | Attach, TCP, step out, koşullu breakpoint yok. |
| Oturum | Açık sekmeler, imleç, zoom, kod geçmişi ve son dosyalar kalıcı; 30 saniyede bir çökme kurtarma kaydı | Breakpoint ve panel düzeni geri yüklenmiyor. |

---

## 2. Tasarım İlkeleri

1. **Editör çekirdeği UI'dan ayrılsın.** `crates/emu8086-editor` (veya `emu8086-editor-core`) saf Rust olsun: buffer, seçim, komutlar, keymap, undo, arama, snippet, LSP istemcisi. GTK3, egui ve rune bu çekirdeği paylaşsın.
2. **Her özellik tek bir command registry'den geçsin.** Menü, kısayol, command palette ve test aynı komut kimliğini kullansın (`editor.undo`, `view.zoomIn`, `editor.toggleComment` gibi).
3. **VS Code'dan alınacaklar:** command palette, quick open, problems/outline, split, breadcrumbs, error lens, breakpoint kenarı, satır içi debug değerleri, `settings.json` + keybindings.
4. **Neovim'den alınacaklar:** opsiyonel Vim modu, `:` komutları, leader, mark/macro/register, dot-repeat, klavye önceliği. Varsayılan kapalı; öğrenciyi ürkütmesin.
5. **Win95 kimliği korunur.** Animasyonlar kısa (100–180 ms), abartısız ve kapatılabilir. `Ayarlar > Görünüm > Hareket` altında "kapalı / sade / tam" seçeneği; işletim sistemi "hareketi azalt" tercihine saygı.
6. **Erişilebilirlik:** klavyeyle tam kullanım, görünür odak halkası, yüksek kontrast teması, renk dışında da bilgi taşıyan ikonlar, ekran okuyucu etiketleri.
7. **Performans bütçesi:** 10.000 satırlık dosyada yazma gecikmesi < 16 ms, kaydırma 60 fps, LSP tamamlama < 100 ms, tipik derleme < 200 ms.
8. **Güvenlik/etik:** RE modülü yalnızca kullanıcının kendi/izinli binary'leri için; üçüncü taraf lisans/DRM atlatma yok.

---

## 3. Hedef Mimari

```mermaid
flowchart TD
    subgraph Core["emu8086-editor-core (saf Rust)"]
        B["Buffer / Rope + Seçim + Çoklu İmleç"]
        C["Command Registry + Keymap"]
        U["Undo Tree + Oturum"]
        S["Arama / Snippet / Folding"]
        L["LSP İstemcisi"]
    end

    subgraph UI["UI Katmanları"]
        G["GTK3/Cairo (main)"]
        E["egui"]
        R["rune (GPU)"]
    end

    subgraph Services["Servisler"]
        LSP["emu8086-lsp"]
        DAP["emu8086-dap (yeni)"]
        ASM["assembler + oracle"]
        CPU["CPU / emülatör çekirdeği"]
    end

    G --> Core
    E --> Core
    R --> Core
    Core --> LSP
    DAP --> CPU
    Core --> ASM
    DAP --> LSP
    ASM --> CPU
```

**Karar notu:** GTK3 `GtkTextView` çoklu imleç, minimap ve gerçek blok seçimde sınırlı. İki yol var:
- **A (önerilen):** `main`'de GTK3 ile "tam editör" setinin %90'ını yap (undo, zoom, font, animasyon, palette, sekmeler, LSP, DAP); çoklu imleç/minimap gibi GPU dostu özellikleri `rune`/`egui` dalında başlat.
- **B:** `main` editörünü Cairo tabanlı özel bir bileşenle değiştir. Tam kontrol verir, ama IME, pano, erişilebilirlik ve bakım maliyeti yüksek.

Plan A ile ilerleniyor; B kapısı, GTK3'te çözülemeyen özellikler için açık tutuluyor.

---

## 4. Özellik Envanteri

### 4.1 Metin düzenleme çekirdeği

- [x] **P0 — Undo / Redo:** `Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`; menü ve toolbar; undo tree (doğrusal yığın yerine dallanabilir); yazma grupları (500 ms duraklama veya imleç hareketiyle böl); seçim ve imleç konumunu geri yükle; replace-all ve LSP rename sonrası tek adımda geri al; 1.000+ adım; `canUndo/canRedo` ile menü pasifleştirme. — *Menü pasifleştirme hariç.*
- [~] **P0 — Kes / kopyala / yapıştır:** sistem panosu, çok satırlı ve blok yapıştırma, yapıştırırken girinti uyarlama, büyük pano içeriğinde onay. — *Sistem panosu GTK ile çalışıyor; girinti uyarlama ve büyük içerik onayı yok.*
- [x] **P0 — Satır işlemleri:** satırı çoğalt (`Ctrl+Shift+D`), yukarı/aşağı taşı (`Alt+↑/↓`), satırı sil (`Ctrl+Shift+K`), satırı birleştir (`Ctrl+J`), satır başı/sonuna akıllı `Home/End`. — *Akıllı `Home`/`End` hariç.*
- [~] **P0 — Girinti:** `Tab`/`Shift+Tab`, soft/hard tab, sekme genişliği, otomatik girinti (label/proc/segment sonrası), yapıştırılan blokta girinti koruma. — *`Tab`/`Shift+Tab` blok girintisi var; otomatik girinti yok.*
- [~] **P0 — Yorum:** `Ctrl+/` ile satır yorumu, blok yorumu, seçimde toggle; mevcut `comment_lines` genişletilsin. — *`Ctrl+/` seçimde de çalışıyor; blok yorumu yok.*
- [~] **P0 — Parantez/köşeli parantez:** eşleştirme vurgusu, otomatik kapatma, seçimi sarma (`(`, `[`, `'`, `"`), yanlış eşleşmede uyarı. — *Eşleştirme vurgusu var; otomatik kapatma, sarma ve uyarı yok.*
- [ ] **P1 — Çoklu imleç:** `Ctrl+Alt+↑/↓`, `Ctrl+D` ile sonraki eşleşmeyi seç, `Alt+tık` ile imleç ekle, tüm eşleşmeleri seç (`Ctrl+Shift+L`), imleç başına undo birleştirme. *(GTK3'te özel Cairo bileşeni veya rune/egui hedefi.)*
- [ ] **P1 — Blok/kolon seçimi:** `Alt+sürükle`, `Shift+Alt+oklar`, dikdörtgen yapıştırma. *(Aynı UI kısıtı.)*
- [ ] **P1 — Seçim zekası:** kelime → ifade → satır → blok büyüt/küçült (`Shift+Alt+→/←`), çift tıkla kelime, üç tıkla satır, `Ctrl+A` tümü.
- [ ] **P1 — Metin dönüşümleri:** büyük/küçük harf (`Ctrl+Shift+U/L`), satırları sırala, tekrarları kaldır, ters çevir, trailing whitespace temizle, seçimde sayı/hex dönüştür.
- [ ] **P1 — Satır sonları ve kodlama:** LF/CRLF dönüştür, UTF-8 / CP437 / Windows-1254 algıla ve dönüştür (Türkçe karakterli kaynaklar için), BOM göster.
- [~] **P0 — Kaydetme:** `Ctrl+S`, farklı kaydet, tümünü kaydet, atomik yazma (temp + rename), dış değişiklik algılama, çakışmada diff, otomatik yedek ve çökme kurtarma. — *Doğrudan ve farklı kaydet, atomik yazma, kapanış uyarısı ve çökme kurtarma var; dış değişiklik algılama ve yedek yok.*
- [~] **P1 — Oturum:** açık sekmeler, imleç/scroll, folding, breakpoint, panel düzeni ve zoom seviyesi geri yüklensin; son kullanılan dosyalar/workspace listesi. — *Sekmeler, imleç, zoom ve son dosyalar geri geliyor; folding, breakpoint ve panel düzeni yok.*
- [ ] **P1 — Pano geçmişi:** son N kopyalamayı gösteren küçük menü; hassas içerik için temizleme.
- [ ] **P2 — Büyük dosya modu:** 10 MB üzeri dosyada syntax/undo kısıtlama, uyarı ve readonly seçeneği.

### 4.2 Görünüm, zoom, font ve animasyon

- [x] **P0 — Zoom in/out:** `Ctrl+=`, `Ctrl+-`, `Ctrl+0` (reset), `Ctrl+fare tekeri`; %50–300 aralığı; durum çubuğunda yüzde; ayar olarak kalıcı. — *Kısayol kararı: `Ctrl++` / `Ctrl+-` / `Ctrl+0` ve `Ctrl+tekerlek`. Durum çubuğunda yüzde var; ayar oturumla kalıcı.*
- [ ] **P0 — Font büyüt/küçült:** `Ctrl+Shift+=` / `Ctrl+Shift+-`; editör font boyutu zoom'dan bağımsız ayarlanabilsin; `Ctrl+0` ikisini de varsayılana döndürsün.
- [ ] **P0 — Font ailesi:** platform monospace listesi + "CP437 görünümü" seçeneği; örnek metin önizlemesi; sistemde olmayan fontta fallback.
- [ ] **P0 — Satır aralığı ve harf aralığı:** Pango attribute ile ayarlanabilir; Win95 yoğunluğu için varsayılan kompakt.
- [ ] **P0 — İmleç animasyonları:** yanıp sönmede yumuşak açma/kapama (ani on/off yerine 120 ms fade), ok tuşlarında 100 ms kayma, seçimde yumuşak vurgu geçişi; imleç kalınlığı/rengi; "kapalı / sade / tam" ve blink hızı ayarı.
- [ ] **P0 — İmleç stili:** çubuk / blok / alt çizgi; INSERT/OVERWRITE göstergesi; odak kaybında soluklaşma.
- [ ] **P1 — Smooth scroll:** fare tekeri ve `PgUp/PgDn` için yumuşak kaydırma; "anında" seçeneği.
- [~] **P1 — Satır numaraları:** mutlak / göreli (Vim) / kapalı; aktif satır vurgusu; 80/100 sütun cetveli; girinti kılavuzları; boşluk karakterlerini göster. — *Mutlak numara var; göreli, cetvel ve girinti kılavuzu yok.*
- [x] **P1 — Kelime kaydırma:** `Alt+Z`; uzun `include`/string satırlarında; satır numarası hizası. — *Ayar kalıcı değil.*
- [ ] **P1 — Minimap:** sağda küçük kod haritası, tıklayınca atlama, hata/breakpoint işaretleri; kapatılabilir. *(GTK3'te Cairo overlay; rune/egui'de daha doğal.)*
- [ ] **P1 — Breadcrumbs:** `dosya > segment > proc > label` yolu; tıklayınca sembole git.
- [~] **P1 — Sekmeler:** çoklu dosya, sürükle-bırak sıralama, pin, "diğerlerini kapat", taşan sekmeler menüsü, değişiklik noktası, önizleme sekmesi. — *Çoklu dosya ve değişiklik işareti var; sıralama, pin, "diğerlerini kapat" yok.*
- [ ] **P1 — Split view:** yatay/dikey bölme, aynı dosyanın iki görünümü, bağımsız scroll; `Ctrl+\`.
- [ ] **P1 — Zen / tam ekran:** `F11`, tüm panelleri gizle, sadece editör; tek tuşla geri.
- [ ] **P1 — Temalar:** Win95 açık, modern koyu, yüksek kontrast; token renkleri ayrı; sistem temasını izleme; font ve renk önizlemesi.
- [~] **P1 — Durum çubuğu:** satır:sütun, seçim karakteri, kodlama, satır sonu, zoom %, INS/OVR, dil, derleme durumu. — *Satır:sütun, zoom, kaydırma ve LSP durumu var; kodlama, satır sonu ve INS/OVR yok.*
- [ ] **P2 — Yüksek DPI / çoklu monitör:** ölçek değişiminde font ve animasyonların bozulmaması.
- [ ] **P2 — Arka plan/odak modu:** "odak satırı" dışını hafif soldurma; hareket azaltma açıkken kapalı.

### 4.3 Arama, gezinme ve komutlar

- [~] **P0 — Bul/değiştir paneli:** regex, büyük/küçük harf, tam kelime, seçim içinde, tümünü değiştir önizlemesi, bulunan/toplam sayacı, sonuçlar arasında `Enter/Shift+Enter`, `Esc` ile kapanma. — *Regex, harf duyarlılığı ve tam kelime var; seçim içinde arama ve önizleme yok.*
- [ ] **P0 — Dosyada/workspace'te ara:** `Ctrl+Shift+F`; sonuç paneli, dosya/klasör filtresi, hariç tutma (`node_modules`, `target`), bulunan satıra atlama; büyük sonuçlarda sanallaştırma.
- [ ] **P0 — Quick open:** `Ctrl+P`; fuzzy dosya adı, son açılanlar, `@` ile sembol, `:` ile satır.
- [x] **P0 — Command palette:** `Ctrl+Shift+P`; tüm komutlar, kısayol etiketi, `>` filtresi, "son kullanılanlar", Türkçe/İngilizce komut adları. — *Komut adları yalnız İngilizce.*
- [~] **P1 — Sembol gezinme:** `Ctrl+Shift+O` dosya sembolleri; `Ctrl+T` workspace sembolleri; segment/proc/label/macro/data ayrımı. — *`Ctrl+Shift+O` var; workspace sembolleri yok.*
- [~] **P1 — Tanıma git / referanslar:** `F12`, `Ctrl+tık`, `Shift+F12`; peek önizleme; tanım bulunamazsa `emu8086.inc` ve include yollarında ara. — *`F12` var; `Ctrl+tık`, referanslar ve peek yok.*
- [~] **P1 — Yeniden adlandır:** `F2`; tüm referansları tek undo adımında güncelle; çakışma/uyarı önizlemesi. — *`F2` var; önizleme yok.*
- [~] **P1 — Gezinme geçmişi:** `Alt+←/→`, son düzenleme konumuna dön (`Ctrl+Shift+Backspace`), sekme MRU (`Ctrl+Tab`). — *Yalnız `Ctrl+Tab` ile sekme değiştirme.*
- [~] **P1 — Outline paneli:** segment/proc/label/macro veri ağacı; tıklayınca git; hata/uyarı rozetleri; arama. — *Aranabilir liste penceresi var; ağaç ve hata rozetleri yok.*
- [ ] **P1 — Problems paneli:** hata/uyarı/bilgi filtreleri, dosya/satır, tıklayınca git; "error lens" satır sonunda özet.
- [ ] **P1 — Yer imleri:** `Ctrl+F2` ekle/kaldır, `Shift+F2` sonraki, isimli yer imleri, oturumda kalıcı.
- [ ] **P1 — Dosya gezgini / workspace:** klasör aç, ağaç, yeni dosya/klasör, yeniden adlandır/sil (onaylı), sürükle-bırak, dosya ikonları.
- [ ] **P2 — "Adrese git":** listing/disassembly modunda `SEG:OFF` veya fiziksel adres girip ilgili kaynak satırına/bellek görünümüne atlama.

### 4.4 Klavye, snippet ve üretkenlik

- [~] **P0 — Merkezi keymap:** tüm komutlar tek registry'de; platforma göre `Ctrl`/`Cmd`; çakışma uyarısı; JSON içe/dışa aktarma; varsayılana dön. — *Registry var; JSON içe/dışa aktarma ve çakışma uyarısı yok.*
- [ ] **P0 — Kısayol düzenleyici:** tuşa bas → komut ata; mevcut kısayolu göster; çakışanları kırmızı işaretle; platform/klavye düzeni (Türkçe Q/F) testi.
- [ ] **P1 — Vim modu (opsiyonel):** normal/insert/visual, hareketler, operator+motion, register, mark, macro (`q`/`@`), `:` komutları, `/` arama, `ciw`/`di(` gibi surround; durum çubuğunda mod göstergesi; cheat sheet.
- [ ] **P1 — Snippet'ler:** `.COM`/`.EXE` iskeleti, `mov/int 21h/ret` kısayolları, veri direktifleri (`db/dw/dd`), proc/macro, aygıt başlatma (`#start=LED_DISPLAY#`, `Traffic_Lights`, `Stepper_motor`, `Thermometer`), `emu8086.inc` prosedürleri; tab stop'ları; kullanıcı snippet JSON'u.
- [~] **P1 — Otomatik tamamlama:** LSP tabanlı; mnemonik, register, direktif, label, macro, include; doküman ve snippet ile; fuzzy sıralama; `Tab`/`Enter` kabul; güvenli olmayan öneriyi gösterme. — *`Ctrl+Space` ayrı liste penceresi açıyor; yazarken açılma, klavyeyle kabul ve doküman yok.*
- [ ] **P1 — Signature help / parameter hints:** `mov`, `int`, `lea`, makrolar için operand sırası ve tip ipucu.
- [ ] **P1 — Hover dokümanı:** instruction açıklaması, etkilenen flag'ler, operand formları, cycle bilgisi, örnek; `F1` mevcut yardım penceresiyle birleşsin.
- [ ] **P1 — Code actions (Alt+Enter):** eksik `HLT`/`RET` ekle, `emu8086.inc` include et, `ORG 100h` ekle, operand boyutu düzelt (`BYTE PTR`), tanımsız sembol oluştur, data direktifini dönüştür, hizala.
- [ ] **P1 — Biçimlendirme:** mnemonikleri büyük/küçük harfe çevir (ayarlı), operandları hizala, yorumları hizala, trailing whitespace temizle, label hizası; "format on save" opsiyonel.
- [ ] **P1 — Makro kaydı/oynatma:** editör içi tuş kaydı (Vim `q` benzeri), tekrar oynat, isimlendirilmiş makrolar.
- [ ] **P2 — "Sonraki eşleşmeyi düzenle" akışı:** `Ctrl+D` ile çoklu imleç/çoklu seçim (pano geçmişi 4.1'de).

### 4.5 8086'ya özel editör zekası

- [x] **P0 — Syntax highlighting:** mnemonic, 8/16-bit register, segment register, direktif, sayı (hex/bin/oct/dec), string/char, yorum, label, macro, include, operatör; tema uyumlu.
- [~] **P0 — Anlık derleme tanılaması:** yazarken 300–500 ms debounce ile assembler; satır/iç aralık hatası; gutter'da hata işareti; `Problems` paneli. — *Canlı denetim çıktı panelinde; gutter işareti ve Problems paneli yok.*
- [ ] **P1 — Semantik vurgulama (LSP):** label/proc/macro/veri sembollerini türlerine göre ayır; tanımsız sembolü soluk göster.
- [ ] **P1 — Inlay hints:** efektif adres (`DS:0200h`), anlık değerin ondalık/hex karşılığı, etkilenen flag'ler (CF/ZF/SF/OF/PF/AF), `INT 21h` fonksiyon adı, port adı, tahmini cycle; her ipucu türü ayrı açılıp kapanabilsin.
- [ ] **P1 — Hover'da canlı değer:** debug sırasında register/bellek değerini göster; "bu değer nereden geldi?" için son yazan komut.
- [ ] **P1 — Linter (öğrenci hataları):** eksik `HLT`/`RET`, dengesiz `PUSH/POP`, `INT 21h` öncesi `AH` yok, `.EXE` için `.MODEL/.STACK` eksik, `.COM` için `ORG 100h` yok, aralık dışı immediate, segment uyumsuzluğu, erişilemeyen kod, yinelenen label, büyük/küçük harf karışıklığı, `emu8086.inc` eksik.
- [ ] **P1 — Sembol tablosu paneli:** ad, tür (VAR/LABEL/PROC/EQU/MACRO), `SEG:OFF`, boyut, eleman sayısı; `Vars` penceresiyle çapraz bağlantı; çift tıkla tanıma git.
- [ ] **P1 — Derlenmiş bayt gutter'ı:** her komutun adresi ve üretilen baytları; hover'da encoding; derleme sonrası canlı güncelleme; "baytları göster/gizle".
- [ ] **P1 — Include ve makro zekası:** `include` dosyasını aç, döngüsel include uyarısı, makro genişletmesini önizle, `emu8086.inc` prosedürlerini tamamla.
- [ ] **P1 — Listing/map görüntüleyici:** assembler listing'i, segment haritası, sembol adresleri; kaynakla çift yönlü senkron scroll.
- [ ] **P2 — "Bu kodu açıkla" paneli:** komut komut doğal dil (TR/EN), çevrimdışı bilgi tabanından; isteğe bağlı AI kancası sonra.
- [ ] **P2 — Veri akışı analizi:** register liveness, def-use zinciri, flag kullanımı, stack derinliği, "AX burada nerede set edildi?" xref'i.
- [ ] **P2 — Kontrol akış grafiği (CFG) ve çağrı grafiği:** basic block'lar, dallar, döngüler, erişilemeyen bloklar, karmaşıklık; kaynak satırıyla senkron.
- [ ] **P2 — Zaman çizelgesi / time-travel:** adım geçmişi, geri/ileri sarma, iki adım arasındaki register/RAM farkı, trace'te yer imi.

### 4.6 LSP entegrasyonu (editör içi)

- [~] **P0 — LSP istemcisi:** `emu8086-lsp` sürecini başlat (veya kütüphane olarak göm), JSON-RPC stdio, incremental document sync, istek iptali, yeniden başlatma. — *Süreç ve stdio JSON-RPC var; senkron tam metinle, istek iptali yok.*
- [~] **P0 — Mevcut yetenekleri bağla:** diagnostics, hover, completion, definition, references, document symbols, rename + prepareRename, semantic tokens, inlay hints, folding, code actions. — *Completion, definition ve rename bağlı; `hover` ve `cached_diagnostics` istemcide yazılı ama arayüz kullanmıyor.*
- [ ] **P1 — Eksik LSP yetenekleri:** formatting/range formatting, workspace symbols, selection range, document highlights, code lens (Assemble/Run), executeCommand (`emu8086.assemble`, `emu8086.run`, `emu8086.debug`), didChangeConfiguration (locale, include yolları, dialect).
- [~] **P1 — Editör dışı kullanım:** Neovim `nvim-lspconfig` ve VS Code eklentisi için hazır config; LSP'yi bağımsız kullanma dokümantasyonu. — *Neovim hazır ([LSP](../packaging/emu8086-lsp/nvim/emu8086_lsp.lua), [LSP + DAP](../docs/neovim-lsp-dap.lua)); VS Code eklentisi yok.*
- [ ] **P1 — Performans:** debounce, istek iptali, artımlı parse, sembol önbelleği; büyük dosyada tamamlama gecikmesi < 100 ms.
- [ ] **P2 — Çoklu workspace:** birden fazla klasör, include path çözümleme, dosya başına dialect (`.8086`, `.286`, `.model`).

### 4.7 DAP — Debug Adapter Protocol

- [~] **P0 — `emu8086-dap` sunucusu:** ayrı binary/crate; launch + attach; stdio ve TCP; VS Code `launch.json` ve Neovim `nvim-dap` ile uyum. — *Launch ve stdio var; attach ve TCP yok.*
- [~] **P0 — Breakpoint'ler:** kaynak satırı, koşullu (`AX == 5`), hit count, logpoint; kalıcılık; gutter'dan ekleme/kaldırma; geçersiz breakpoint uyarısı. — *Kaynak satırı ve geçersiz satır bildirimi var; koşul, hit count ve logpoint yok.*
- [~] **P0 — Adımlama:** continue, pause, step over (`F10`), step in (`F11`), step out (`Shift+F11`), restart (`Ctrl+Shift+F5`), stop (`Shift+F5`); step back varsa DAP `stepBack`. — *continue, next, stepIn, stepBack var; step out ve restart yok. `pause`, `continue` sürerken işlenemiyor.*
- [~] **P0 — Durum görünümü:** threads, stackTrace, scopes (Registers, Flags, Segments, Stack), variables (register, memory), evaluate (`?AX`, `[DS:SI]`, `BYTE PTR [BX]`), setVariable. — *Registers, Segments ve Flags var; `evaluate` yalnız yazmaç adı tanıyor, Stack scope'u yok.*
- [~] **P0 — Bellek:** readMemory / writeMemory, disassemble isteği, loadedSources, source mapping (`.COM` 0x100, `.EXE` segmentleri). — *readMemory, writeMemory ve disassemble var; loadedSources yok.*
- [ ] **P1 — Özel istekler:** register/flag paketi, aygıt I/O durumu, trace kaydı, "assemble & reload", ekran/klavye olayları.
- [ ] **P1 — Editör içi debug UI:** mevcut satır oku, satır içi register değerleri, değişen değer vurgusu, watch ifadeleri, breakpoint listesi, debug console.
- [ ] **P1 — Oturum yönetimi:** tek oturum, başlatma yapılandırması (program, argümanlar, çalışma dizini, `.ini`), hata çıktısı, yeniden başlatmada durum temizliği.
- [ ] **P2 — Zaman yolculuğu:** DAP üzerinden geri adım, trace scrub, snapshot karşılaştırma.
- [ ] **P2 — Uzak debug:** varsayılan kapalı; yalnızca localhost, token/izin ile; güvenlik notu.

### 4.8 Kaynak analizi / tersine mühendislik çalışma alanı

- [ ] **P1 — Binary aç:** `.com`, `.exe`, `.bin`; format algıla, doğru base'e yükle (`.COM` 0x100), segment/offset göster.
- [ ] **P1 — Disassembly görünümü:** adres, bayt, mnemonic, operand; sembol ve yorum ekleme; xref'ler; kaynakla eşleşen satıra atlama.
- [ ] **P1 — CFG / call graph:** basic block renkleri, dallar, döngüler, çağrı grafiği; şüpheli/erişilemeyen bloklar.
- [ ] **P1 — Sembol kurtarma:** call/jump hedeflerinden label, string ve INT kullanımından isim önerisi, veri/kod ayrımı; kullanıcı yeniden adlandırması ve yorumu kalıcı.
- [ ] **P1 — Arama:** bayt dizisi, string, immediate, `INT xx`, port I/O, bellek adresi; sonuçlardan disassembly'ye atlama.
- [ ] **P2 — Kaynak-binary diff:** kaynaktan üretilen `.com/.exe` ile referans binary arasında bayt farkı; ilk farkı göster, kaynak satırına bağla; oracle çıktısıyla karşılaştırma.
- [ ] **P2 — Patch/annotate:** kopya üzerinde bayt düzenleme, yama kaydet, geri al; yalnızca kullanıcının kendi/izinli binary'leri.
- [ ] **P2 — Kaynak iskeleti çıkarımı:** proc/stack frame/print döngüsü gibi kalıpları tanıyıp yorumlu iskelet üretme (tam decompiler değil).
- [ ] **P2 — Listing/map içe aktarma:** MASM/TASM/emu8086 listing ve map dosyalarından sembol birleştirme.
- [ ] **Not:** Üçüncü taraf yazılımlarda lisans/DRM atlatma, kopya koruma kırma veya izinsiz tersine mühendislik kapsam dışı.

### 4.9 Ayarlar, oturum ve erişilebilirlik

- [~] **P0 — `settings.json`:** global + workspace (`.emu8086/settings.json`); şema ve otomatik tamamlama; ayar arama; varsayılana dön. — *Editör ayarları oturum dosyasında kalıcı; ayrı `settings.json` yok.*
- [~] **P0 — Ayar UI'ı:** Görünüm (zoom, font, tema, animasyon), Editör (tab, wrap, undo, otomatik kaydet), Derleme (output dizini, FASM, uyarı seviyesi), Debug (breakpoint, trace), Dil (TR/EN). — *`Options` penceresi derleme ve aygıt ayarlarını içeriyor; editör, görünüm ve dil ayarı yok.*
- [~] **P0 — Oturum/kurtarma:** açık sekmeler, imleç/scroll, folding, breakpoint, panel düzeni, zoom/font; çökme sonrası kurtarma. — *Folding, breakpoint ve panel düzeni yok.*
- [ ] **P1 — Erişilebilirlik:** yüksek kontrast, ölçeklenebilir UI, odak halkası, klavye tuzakları yok, ekran okuyucu etiketleri, animasyon azaltma, renk körü dostu işaretler.
- [x] **P1 — i18n:** tüm komut/menü/ayar metinleri TR/EN; mevcut yardım locale'i ile uyum.
- [ ] **P1 — Log ve tanılama:** editör/LSP/DAP log dosyası, "tanılama bilgisi kopyala", gizli bilgi redaksiyonu.
- [ ] **P2 — Gizlilik:** varsayılan telemetri yok; isteğe bağlı, açık rıza ile.

### 4.10 Test ve kabul kriterleri

- [~] **P0 — Birim testleri:** buffer, undo/redo, komutlar, keymap, arama, snippet, oturum; saf çekirdek için hızlı testler. — *Çekirdek ve oturum testleri var; snippet özelliği henüz yok.*
- [~] **P0 — GUI smoke:** aç/ kaydet / bul-değiştir / zoom / font / undo-redo / sekme / çökme kurtarma; screenshot doğrulaması. — *Yalnız `--verify-screenshots`.*
- [x] **P0 — LSP entegrasyonu:** initialize, didOpen/didChange, diagnostics, hover, completion, definition, rename, code action, inlay hint; mevcut `tests/lsp_integration.rs` genişletilsin.
- [~] **P0 — DAP entegrasyonu:** launch, breakpoint, step, stack, variables, evaluate, memory; VS Code ve Neovim istemcisiyle manuel doğrulama. — *Otomatik test var; VS Code ile denenmedi.*
- [ ] **P1 — Performans:** 10k/100k satır açma, yazma gecikmesi, scroll fps, bellek; regresyon eşiği.
- [ ] **P1 — Klavye düzeni:** Türkçe Q/F, ABD, Almanya; `Ctrl+Alt`/AltGr çakışmaları; IME kompozisyonu.
- [ ] **P1 — Platform:** Linux (X11/Wayland), macOS (Cmd), Windows; yüksek DPI; paketleme sonrası font ve kısayol testi.
- [ ] **P2 — Erişilebilirlik testi:** klavye-only senaryo, ekran okuyucu, kontrast.

---

## 5. Fazlı Yol Haritası

### Faz E0 — Çekirdek ve temel (1–2 hafta)
- [x] `crates/emu8086-editor` iskeleti: buffer, seçim, command registry, keymap, undo tree.
- [~] `settings.json` + keybindings altyapısı; mevcut komutları registry'ye taşı. — *Komutlar registry'de; ayar ve kısayol dosyası yok.*
- [x] Editörde `set_text_view_text` yerine artımlı buffer güncellemeleri; undo'nun bozulmaması.
- [~] Testler ve benchmark iskeleti. — *Testler var, benchmark yok.*

### Faz E1 — "Tam editör" hissi (2–3 hafta)
- [~] Undo/redo UI ve gruplama; kes/kopyala/yapıştır; satır işlemleri; girinti; yorum. — *Otomatik girinti ve blok yorumu yok.*
- [~] Zoom, font boyutu/ailesi, satır aralığı; imleç animasyonları; smooth scroll; durum çubuğu. — *Zoom ve durum çubuğu tamam; font ailesi ve satır aralığı yok.*
- [~] Gelişmiş bul/değiştir; go-to-line; sekmeler; oturum kaydetme/kurtarma. — *Oturum kaydetme/kurtarma var; seçim içinde arama ve sekme sıralama yok.*
- [ ] Ayarlar UI'ı ve kalıcılık.

### Faz E2 — Gezinme ve üretkenlik (2–3 hafta)
- [~] Command palette, quick open, dosya gezgini, outline, problems. — *Palette ve outline var; quick open, gezgin ve problems yok.*
- [~] Sembol gezinme, tanıma git/referanslar, rename; gezinme geçmişi. — *Referanslar ve gezinme geçmişi yok.*
- [ ] Snippet'ler, keybinding editörü, Vim modu (opsiyonel).
- [ ] Split view, breadcrumbs, minimap (UI kısıtına göre).

### Faz E3 — LSP istemcisi (1–2 hafta)
- [~] Mevcut LSP yeteneklerini editöre bağla. — *3 yetenek bağlı: completion, definition, rename.*
- [ ] Formatting, workspace symbols, code lens, executeCommand, configuration.
- [~] Neovim/VS Code için hazır kullanım dokümantasyonu. — *VS Code yok.*
- [ ] Performans ve hata toleransı.

### Faz E4 — Debug ve DAP (2–3 hafta)
- [~] `emu8086-dap` sunucusu; breakpoint, step, stack, variables, evaluate, memory. — *Eksikler §4.7'de.*
- [ ] Editör içi debug UI: satır oku, inline değerler, watch, debug console.
- [ ] VS Code ve Neovim ile uçtan uca doğrulama.

### Faz E5 — 8086 zekası ve analiz (2–3 hafta)
- [ ] Inlay hints, linter, sembol tablosu, bayt gutter'ı, listing/map.
- [ ] CFG, call graph, veri akışı, zaman çizelgesi.
- [ ] "Bu kodu açıkla" (çevrimdışı).

### Faz E6 — RE çalışma alanı (opsiyonel, 3+ hafta)
- [ ] Binary aç/disassemble/xref/sembol kurtarma.
- [ ] Kaynak-binary diff, patch/annotate, listing içe aktarma.
- [ ] Etik sınırlar ve dokümantasyon.

---

## 6. Önerilen Kısayol Haritası

| İşlem | Kısayol | Not |
| :--- | :--- | :--- |
| Geri al / ileri al | `Ctrl+Z` / `Ctrl+Y`, `Ctrl+Shift+Z` | Menüde de görünür. |
| Zoom in/out/reset | `Ctrl++` / `Ctrl+-` / `Ctrl+0` | `Ctrl+fare` de çalışır. `Ctrl+=` 15 Aralık'ta kaldırıldı. |
| Font büyüt/küçült | `Ctrl+Shift+=` / `Ctrl+Shift+-` | Zoom'dan bağımsız. |
| Bul / değiştir | `Ctrl+F` / `Ctrl+H` | `F3` sonraki. |
| Dosyada ara | `Ctrl+Shift+F` | Workspace sonuç paneli. |
| Quick open | `Ctrl+P` | `@` sembol, `:` satır. |
| Command palette | `Ctrl+Shift+P` | Tüm komutlar. |
| Satıra git | `Ctrl+G` | Mevcut. |
| Sembole git | `Ctrl+Shift+O` | Outline. |
| Tanıma git / referans | `F12` / `Shift+F12` | `Ctrl+tık` da. |
| Yeniden adlandır | `F2` | LSP. |
| Yorum toggle | `Ctrl+/` | Mevcut. |
| Kelime kaydırma | `Alt+Z` | Görünüm. |
| Tam ekran / zen | `F11` | Panelleri gizle. |
| Sekme değiştir | `Ctrl+Tab` | MRU. |
| Gezinme geri/ileri | `Alt+←` / `Alt+→` | Geçmiş. |
| Kod geçmişi | `F4` | Oynatma ve JSON çıktısı. |
| Derle & çalıştır | `F5` | Mevcut; debug oturumunda `F5` = continue olacak (karar aşağıda). |
| Breakpoint | `F9` | Gutter'da da. |
| Step over/in/out | `F10` / `F11` / `Shift+F11` | Debug oturumu. |
| Durdur / yeniden başlat | `Shift+F5` / `Ctrl+Shift+F5` | Debug oturumu. |

**Çakışma kararı:** Bugün `F5` "Compile & Emulate". Debug oturumu aktifken `F5`'in "continue" olması VS Code alışkanlığına uyar; oturum yokken derle+çalıştır olarak kalabilir. Alternatif: derlemeyi `Ctrl+F5`'e taşımak. Bu karar Faz E4'te netleştirilecek.

---

## 7. Riskler ve Açık Kararlar

| Konu | Risk | Öneri |
| :--- | :--- | :--- |
| GTK3 `GtkTextView` sınırı | Çoklu imleç, minimap, blok seçim zor | Çekirdeği ayır; bu özellikleri `rune`/`egui` dalında başlat. |
| `GtkSourceView` eklemek | Yeni bağımlılık, platform paketleme yükü | Önce mevcut `GtkTextView` + overlay; yetmezse değerlendir. |
| İmleç animasyonu | GTK kendi imlecini çizer; IME ve erişilebilirlik bozulabilir | Özel Cairo overlay; "animasyon kapalı"da yerleşik imleç. |
| Undo bütünlüğü | LSP rename/replace-all geçmişi bozabilir | Tüm değişiklikler tek `user_action` bloğunda; buffer reset yok. |
| Türkçe karakter/CP437 | Kaynak kodlama karışıklığı | Kodlama algıla/dönüştür; testlerde Türkçe label ve string. |
| Kısayol çakışması | `F5`, `F2`, `Ctrl+Q` gibi mevcut bağlar | Registry + çakışma uyarısı; kararları Faz E1/E4'te ver. |
| Animasyon fazlalığı | Öğrenciyi yorar, Win95 kimliğini bozar | Varsayılan "sade"; süre 100–180 ms; hareket azaltma. |
| RE modülü | Etik/kötüye kullanım | Yalnızca kendi/izinli binary; lisans/DRM atlatma yok; uyarı metni. |
| Kapsam şişmesi | Üç proje aynı anda | Her fazda tek uçtan uca dilim; E1 bitmeden E2'ye geçmemek. |

**Açık kararlar:**
1. "Tam editör" öncelikli hedef `main` GTK3 mü, `rune` mu? (Öneri: çekirdek + LSP/DAP `main`; çoklu imleç/minimap `rune`.)
2. `GtkSourceView` kullanılacak mı?
3. `F5` derle mi, debug continue mu? (Oturum durumuna göre çift davranış öneriliyor.)
4. Vim modu varsayılan kapalı mı? (Öneri: evet, kapalı.)
5. RE modülü ilk sürümde mi, Faz E6'da mı? (Öneri: E6.)

---

## 8. Mevcut Kod Referansları

- Editör kurulumu ve kısayollar: [`src-tauri/src/gui/frm_main.rs`](../src-tauri/src/gui/frm_main.rs)
- Bul/değiştir ve HTML export: [`src-tauri/src/gui/editor_ops.rs`](../src-tauri/src/gui/editor_ops.rs)
- Win95 teması: [`src-tauri/src/gui/win95_theme.rs`](../src-tauri/src/gui/win95_theme.rs)
- LSP sunucusu: [`crates/emu8086-lsp/src/server.rs`](../crates/emu8086-lsp/src/server.rs), [`analysis.rs`](../crates/emu8086-lsp/src/analysis.rs), [`knowledge.rs`](../crates/emu8086-lsp/src/knowledge.rs)
- LSP entegrasyon testleri: [`crates/emu8086-lsp/tests/lsp_integration.rs`](../crates/emu8086-lsp/tests/lsp_integration.rs)
- Diğer UI dalları: `egui` (`crates/emu8086-gui/src/editor.rs`), `rune` (`crates/emu8086-rune/src/main.rs`)
- Vars/emülatör UX planı: [`plan_vars_and_emulator_ux.md`](plan_vars_and_emulator_ux.md)

---

## 9. Revizyon Notu (13 Aralık 2026 — Helix/Neovim/VS Code Kod Kıyaslaması)

`spikes/editor-refs/` altındaki Helix (`helix-core`, `helix-term`), Neovim (`undo`, `extmark`, `keymap`) ve VS Code (`pieceTreeTextBuffer`, `CommandsRegistry`, `KeybindingResolver`) çekirdekleriyle yapılan doğrudan kod kıyaslaması sonucunda uygulama kararları netleştirildi:

- **Buffer ve Undo:** Helix modeli (`ropey::Rope` + `Transaction` + `History` undo ağacı) seçildi; VS Code PieceTree ve Neovim C bağlı liste karmaşıklığı olmadan undo/redo ve artımlı senkronizasyonu tek modelde toplar.
- **Komut ve Keymap:** VS Code `CommandRegistry` + `when` context ile Helix `KeyTrieNode` birleştirilecek (`F5` derle vs debug continue çakışması `when: debugActive` ile çözülür).
- **LSP Entegrasyonu:** `crates/emu8086-lsp` analiz çekirdeği GUI editöre in-process gömülecek (0 ms gecikme); `emu8086-lsp` stdio binary'si Neovim/VS Code için korunacak.
- **GTK3 Sınırları:** Özel Cairo imleç animasyonu, çoklu imleç, blok seçim ve minimap `main` GTK3'te zorlanmayacak; `emu8086-editor` çekirdeği çoklu `Selection`'ı destekleyecek, UI tarafı GPU tabanlı `rune` dalında açılacak. Tam Vim emülasyonu yerine `nvim` LSP/DAP yapılandırması öncelikli tutulacak.
