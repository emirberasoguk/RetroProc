# `emu8086-native` Aşamalı İş Planı

> **Tarih:** 20 Aralık 2026, v0.2.1 (`9d2cb51`). **Durum:** dört aşama da bitti ve v0.3.0'da toplandı; Linux'ta elle denendi. Windows ve VS Code elle denenmedi.
> **İşaretler:** `[x]` yapıldı · `[~]` kısmen · `[ ]` yapılmadı
> **Kapsam:** Kalan 109 madde. 73 madde dört aşamada, 36 madde yapılmayacak. Ayrıntılar [`plan_editor_features.md`](plan_editor_features.md) ve [`plan_vars_and_emulator_ux.md`](plan_vars_and_emulator_ux.md) içinde; bu dosya yalnız sırayı belirler.
> Madde bitince iki dosyada da işaretlenir. Sürüm numaraları öneridir.

## Çalışma kuralları

- Aşama içinde gruplar sırayla yapılır; her grup ayrı ve gerçek commit'lere bölünür.
- Her değişiklikten sonra "Emu8086 Native (Test)" kurulumu güncellenir, oradan denenir.
- Bir aşama bitmeden sonrakine geçilmez. Yeni fikir ayrıca not edilir, aşamaya eklenmez.
- Yeni kod `Cpu8086` alanlarına yeni doğrudan erişim eklemez; küçük bir erişim fonksiyonu kullanır. Aşama 5 böylece büyümez.
- Win95 görünümü korunur. Yeni özellik ayarlardan kapatılabilir, sade varsayılanla gelir.
- Dal, push ve yayın öncesinde onay alınır.

## Aşama 1: Ayarlar ve günlük düzenleme (v0.3.0, 22 madde)

Önce ayar altyapısı gelir, çünkü sonraki her özelliğin açma kapama düğmesi oraya konacak.

**Hazır olan:** Ayar alanlarının bir kısmı (font ailesi, font boyutu, sekme genişliği, otomatik girinti) `EditorSettings` içinde hazır; arayüzü yok.

### Ayarlar

- [x] P0 · **settings.json:** Ayrı, elle düzenlenebilir `settings.json`; varsayılana dönme
- [x] P0 · **Ayar UI'ı:** Options penceresine Editör, Görünüm ve Dil sekmeleri
- [x] P0 · **Merkezi keymap:** Kısayolları JSON olarak alma ve verme, çakışma uyarısı
- [x] P0 · **Kısayol düzenleyici:** Tuşa basıp kısayol atama penceresi

### Görünüm

- [x] P0 · **Font büyüt/küçült:** Zoom'dan bağımsız font boyutu
- [x] P0 · **Font ailesi:** Font seçimi ve önizleme, font yoksa yedek
- [x] P0 · **Satır aralığı ve harf aralığı:** Satır aralığı ayarı; harf aralığı GTK'da kolaysa
- [x] P0 · **İmleç stili:** Çubuk, blok ya da alt çizgi imleç
- [x] P1 · **Satır numaraları:** Göreli satır numarası, sütun cetveli, girinti kılavuzu
- [x] P1 · **Durum çubuğu:** Durum çubuğunda kodlama, satır sonu ve INS/OVR
- [x] P1 · **Zen / tam ekran:** `F11` ile yalnız editör

### Düzenleme

- [x] P0 · **Girinti:** Etiket ve PROC sonrası otomatik girinti
- [x] P0 · **Kes / kopyala / yapıştır:** Yapıştırırken girinti uydurma, çok büyük içerikte onay
- [x] P0 · **Yorum:** Blok yorumu
- [x] P0 · **Parantez/köşeli parantez:** Otomatik kapatma, seçimi sarma, yanlış eşleşme uyarısı
- [x] P1 · **Seçim zekası:** Seçimi kelimeden bloğa büyütme ve küçültme
- [x] P1 · **Metin dönüşümleri:** Harf çevirme, satır sıralama, sondaki boşlukları silme
- [x] P1 · **Sekmeler:** Sekme sıralama, sabitleme, diğerlerini kapatma

### Dosya güvenliği

- [x] P0 · **Kaydetme:** Dışarıda değişen dosyayı fark etme, yedek alma
- [x] P1 · **Satır sonları ve kodlama:** LF/CRLF ve UTF-8, CP437, Windows-1254 dönüşümü

### Platform denemesi

- [ ] P1 · **Platform:** v0.2.1'i gerçek Windows'ta elle deneme; konsol, Türkçe açılış, yardım araması
- [x] P1 · **Klavye düzeni:** Türkçe Q/F ve AltGr çakışmaları

**Bitti sayılması için:** Bütün yeni ayarlar yeniden açılışta korunuyor. CP437 ve 1254 dosyalar bozulmadan açılıp kaydediliyor. Windows denemesi yapıldı.

## Aşama 2: Arama, gezinme ve LSP'yi bağlama (v0.4.0, 18 madde)

Kazancı en yüksek aşama: LSP sunucusunun yaptığı işler ekranda görünür olacak.

**Hazır olan:** Sunucu hover, referans, semantik renk, inlay hint, katlama ve code action veriyor. Editör yalnız tamamlama, tanıma git ve yeniden adlandırmayı kullanıyor.

### LSP temeli

- [x] P0 · **LSP istemcisi:** Artımlı senkron ve istek iptali
- [x] P0 · **Mevcut yetenekleri bağla:** Hover, referans, katlama ve tanılamayı arayüze bağlama
- [x] P1 · **Performans:** Debounce ve önbellek; tamamlama 100 ms altında

### Yazarken yardım

- [x] P0 · **Anlık derleme tanılaması:** Kenarda hata işareti
- [x] P1 · **Problems paneli:** Problems paneli, tıklayınca satıra gitme
- [x] P1 · **Otomatik tamamlama:** Yazarken açılan, klavyeyle kabul edilen tamamlama
- [x] P1 · **Hover dokümanı:** Komutun üstünde açıklama ve etkilenen bayraklar
- [x] P1 · **Code actions:** `Alt+Enter` düzeltmeleri: eksik `RET`, `ORG 100h`, `BYTE PTR`
- [x] P1 · **Semantik vurgulama (LSP):** Etiket, PROC, makro ve veriye ayrı renk

### Arama ve gezinme

- [x] P0 · **Bul/değiştir paneli:** Seçim içinde arama, değiştirme önizlemesi
- [x] P0 · **Dosyada/workspace'te ara:** `Ctrl+Shift+F` ile proje klasöründe arama
- [x] P0 · **Quick open:** `Ctrl+P` ile dosya açma
- [x] P1 · **Sembol gezinme:** Bütün dosyalarda sembol arama
- [x] P1 · **Tanıma git / referanslar:** `Ctrl+tık` ve referans listesi
- [x] P1 · **Yeniden adlandır:** Yeniden adlandırma önizlemesi
- [x] P1 · **Gezinme geçmişi:** `Alt+←/→` ile önceki konuma dönme
- [x] P1 · **Outline paneli:** Outline'da ağaç ve hata işaretleri
- [x] P1 · **Yer imleri:** Kalıcı yer imleri

**Bitti sayılması için:** Hatalı bir kaynakta hata kenarda ve panelde görünüyor, tıklayınca satıra gidiyor. LSP kapansa bile editör çalışıyor.

## Aşama 3: Hata ayıklama ve emülatör pencereleri (v0.5.0, 17 madde)

Derste en çok kullanılan kısım. DAP ve Win95 pencereleri aynı CPU durumunu gösterdiği için birlikte yürür.

**Hazır olan:** Adımlama, geri adım, bellek okuma ve disassemble çalışıyor. Breakpoint'ler F2 ve satır tıklamasıyla emülatörde var.

### DAP sunucusu

- [x] P0 · **Adımlama:** Step out, restart ve program koşarken çalışan pause
- [x] P0 · **Breakpoint'ler:** Koşullu breakpoint, sayaç ve logpoint
- [x] P0 · **Durum görünümü:** `[DS:SI]` gibi ifadeler ve Stack görünümü
- [x] P0 · **Bellek:** `loadedSources`
- [x] P0 · **emu8086-dap sunucusu:** Attach ve TCP; yalnız localhost
- [x] P1 · **Oturum yönetimi:** Başlatma ayarları, temiz yeniden başlatma
- [~] P0 · **DAP entegrasyonu:** VS Code ve Neovim ile uçtan uca deneme

### Editörde hata ayıklama

- [x] P1 · **Editör içi debug UI:** Kenardan breakpoint, geçerli satır oku, watch listesi
- [x] P1 · **Hover'da canlı değer:** Register ve bellek üstünde canlı değer
- [x] P1 · **Oturum:** Breakpoint, katlama ve panel düzenini oturuma ekleme
- [x] P0 · **Oturum/kurtarma:** Aynı bilgileri çökme kurtarmaya da ekleme

### Emülatör pencereleri

- [x] **1 MB Boyunca Kaydırma:** Memory'ye kaydırma çubuğu ve PgUp/PgDn
- [x] **Değişken / Adres Atlama & Değişim Vurgusu:** Değişkene atlama ve baytlarını vurgulama
- [x] **Gerçek 3 Sütunlu Yerleşim:** Orta sütunda tıklayıp RAM düzenleme, sade Disassembly
- [x] **Registers Temizliği & Canlı Vurgu:** Registers'ta odak çıkınca yazma
- [x] **Tutarlı başlık & çerçeve:** Memory, Extended Viewer ve Flags'e durum çubuğu
- [x] **Ortak Cairo tablo stili:** Memory List ve OrigCode'a sütun başlığı

**Bitti sayılması için:** Koşullu breakpoint hem DAP'ta hem arayüzde duruyor. Sonsuz döngü pause ile kesiliyor. Memory penceresi klavyeyle baştan sona geziliyor.

## Aşama 4: 8086 zekâsı ve sağlamlaştırma (v0.6.0, 16 madde)

Öğrenciye hatasını gösteren özellikler, ardından mimari değişikliğe girmeden önce test güvencesi.

**Hazır olan:** Inlay hint sunucuda hazır. Linter'ın bir benzeri `emu8086-mcp` içinde var; kuralları oradan almak denenir.

### Öğrenciye yardım

- [x] P1 · **Linter (öğrenci hataları):** Dengesiz PUSH/POP, eksik `RET`, boş `AH` ile `INT 21h` uyarıları
- [x] P1 · **Snippet'ler:** COM/EXE iskeleti, aygıt ve `emu8086.inc` snippet'leri
- [x] P1 · **Signature help / parameter hints:** Komutun operand ipuçları
- [x] P1 · **Inlay hints:** Onluk/hex karşılık, `INT 21h` işlev adı gibi satır içi bilgiler
- [x] P1 · **Include ve makro zekası:** Include dosyasını açma, makro açılımını görme
- [x] P1 · **Biçimlendirme:** Komut, operand ve yorum hizalama

### Derleme görünümleri

- [x] P1 · **Derlenmiş bayt gutter'ı:** Her satırın adresi ve baytları
- [x] P1 · **Sembol tablosu paneli:** Sembol tablosu, Vars ile bağlantılı
- [x] P1 · **Listing/map görüntüleyici:** Kaynakla birlikte kayan listing

### Dışarıdan kullanım

- [x] P1 · **Eksik LSP yetenekleri:** LSP'ye biçimlendirme ve proje sembolleri
- [~] P1 · **Editör dışı kullanım:** VS Code eklentisi

### Sağlamlık

- [x] P0 · **Birim testleri:** Snippet dahil çekirdek testleri
- [~] P0 · **GUI smoke:** Aç, kaydet, bul, geri al için GUI testi; eski `16_frmCodeHistory.png` de yenilenir
- [x] P1 · **Performans:** 10 bin ve 100 bin satır ölçümü
- [x] P1 · **Erişilebilirlik:** Odak halkası, klavyeyle tam kullanım, yüksek kontrast
- [x] P1 · **Log ve tanılama:** Log dosyası ve tanılama bilgisini kopyalama

**Bitti sayılması için:** Linter'ın her kuralı için hatalı ve temiz birer örnek testte. GUI testi üç platformda koşuyor. Bu testler Aşama 5'in güvenlik ağı.

## Aşama 5: Modüler işlemci yapısı

Yeni işlemci eklenmez; kullanıcı fark görmemelidir.

1. [ ] **Mevcut davranışı kilitle.** 525 programlık assembler kıyası ve 8088 kayıtları başlangıç sonucu olarak saklanır.
2. [ ] **`Islemci` trait'ini `Cpu8086` üstüne sar.** Davranış değişmez. Bellek alanı kimliği baştan konur; 8051'in ayrı uzayları bunu gerektirir.
3. [ ] **GUI ve DAP'ı trait'e geçir.** Rapordaki ölçüme göre 171 satır doğrudan erişiyor. Pencere pencere ilerlenir.
4. [ ] **Assembler, disassembler ve LSP bilgisini ayır.** Komut tablosu, yardım ve sözdizimi renkleri işlemciye bağlı hâle gelir.
5. [ ] **Register ve bayrak pencerelerini tanımdan çiz.** 8086'nın görüntüsü aynı kalır.

**Bitti sayılması için:** 8088 ve 525 program sonuçları başlangıçla aynı; GUI ve DAP'ta `Cpu8086` adı geçmiyor.

## Aşama 6: Yeni işlemciler

Sıra Aşama 5 bitince seçilir. Her işlemci ayrı sürüm olur.

- [ ] **8051:** Türkiye'de ders karşılığı var. Çekirdek yazılır; hazır test seti bulunamadı.
- [ ] **x86 (80386):** 8086'nın devamı ama iş yükü yüksek: 32 bit register, yeni adresleme, korumalı kip. Kapsamı önce daraltılmalı.
- [ ] **6502, Z80, RISC-V:** Hazır Rust çekirdeği 6502 ve Z80 için var. Mimariyi sınamak için ucuz aday olarak duruyor.

## Yapılmayacaklar (36 madde)

20 Aralık 2026'da kapsam dışı bırakıldı. Gerekçeleri aşağıda.

### Binary analizi

Disassembler zaten Aşama 5'te işlemciye göre ayrılacak. Önce yazılırsa iki kez yazılır.

- P1 · Binary aç
- P1 · Disassembly görünümü
- P1 · CFG / call graph
- P1 · Sembol kurtarma
- P1 · Arama
- P2 · Kaynak-binary diff
- P2 · Patch/annotate
- P2 · Kaynak iskeleti çıkarımı
- P2 · Listing/map içe aktarma

### GTK3'te zor olanlar

Çoklu imleç, blok seçimi ve minimap plana göre `main` için zaten kapsam dışı. İmleç animasyonu P0 görünüyor ama GTK kendi imlecini çiziyor; kazancı az, riski yüksek.

- P1 · Çoklu imleç
- P1 · Blok/kolon seçimi
- P2 · "Sonraki eşleşmeyi düzenle" akışı
- P1 · Minimap
- P0 · İmleç animasyonları
- P1 · Smooth scroll

### Derste az işe yarayanlar

Quick open ve proje araması dosya gezgininin işini büyük ölçüde görür. Vim isteyen için Neovim ayarı hazır.

- P1 · Pano geçmişi
- P2 · Büyük dosya modu
- P1 · Breadcrumbs
- P1 · Split view
- P2 · Arka plan/odak modu
- P1 · Dosya gezgini / workspace
- P2 · "Adrese git"
- P1 · Vim modu
- P1 · Makro kaydı/oynatma
- P2 · Çoklu workspace

### İleri analiz

Aşama 3 ve 4 bitmeden temeli yok. Geri adım bugün de çalışıyor.

- P2 · "Bu kodu açıkla" paneli
- P2 · Veri akışı analizi
- P2 · Kontrol akış grafiği (CFG) ve çağrı grafiği
- P2 · Zaman çizelgesi / time-travel
- P1 · Özel istekler
- P2 · Zaman yolculuğu
- P2 · Uzak debug

### Karar ya da kural

Koyu tema Win95 görünümü kararıyla çelişebilir. Telemetri yok, böyle kalır. Yüksek DPI ve ekran okuyucu testi ihtiyaç çıkınca.

- P1 · Temalar
- P2 · Yüksek DPI / çoklu monitör
- P2 · Gizlilik
- P2 · Erişilebilirlik testi
