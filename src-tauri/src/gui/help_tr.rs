//! Turkish version of the help topics. Entry `i` translates `HELP_TOPICS[i]`
//! (same order); code lines are identical to the English text.

pub struct HelpTr {
    pub title: &'static str,
    pub body: &'static str,
    /// Example with translated comments; `None` keeps the English example.
    pub example: Option<&'static str>,
}

pub const HELP_TOPICS_TR: &[HelpTr] = &[
    // ==================== TUTORIALS ====================
    HelpTr {
        title: "1. Başlangıç ve 8086 Yazmaçları",
        body: "\
# 8086 CPU Mimarisi ve Yazmaçlar

Intel 8086, 20 bitlik adres yoluna (1 MB RAM) sahip 16 bitlik bir mikroişlemcidir.

## Genel Amaçlı Yazmaçlar (16 bit / 8 bit)
  AX (AH:AL) - Biriktirici (aritmetik, G/Ç, MUL/DIV)
  BX (BH:BL) - Taban yazmacı (bellek adresleme [BX])
  CX (CH:CL) - Sayaç (LOOP, REP, CL ile kaydırmalar)
  DX (DH:DL) - Veri (DX içinde port adresi, 32 bit MUL/DIV)

## İşaretçi ve Dizin Yazmaçları
  SI - Kaynak Dizini      DI - Hedef Dizini
  BP - Taban İşaretçisi   SP - Yığın İşaretçisi
  IP - Komut İşaretçisi (CS ile birlikte CS:IP olarak kullanılır)

## Bölüm (Segment) Yazmaçları
  CS - Kod Bölümü         DS - Veri Bölümü
  SS - Yığın Bölümü       ES - Ek Bölüm

Fiziksel Adres = (Bölüm * 16) + Ofset  (örn. 0700:0100 -> 07100h)

## emu8086'da Hızlı Çalışma Akışı
  1. Kodu yazın veya Yeni'ye tıklayıp COM / EXE / BIN / BOOT şablonunu seçin.
  2. Derlemek ve emülatörü açmak için Öykün'e (veya Derle'ye) tıklayın.
  3. Adım, Geri Adım, Çalıştır'ı kullanın ya da kırmızı kesme noktası için bir satıra tıklayın.",
        example: None,
    },
    HelpTr {
        title: "2. Bellek Adresleme Kipleri",
        body: "\
# 8086 Bellek Adresleme Kipleri

Bellek köşeli parantezlerinin [ ... ] içinde yalnızca dört yazmaç bulunabilir:
  Taban yazmaçları:  BX, BP
  Dizin yazmaçları:  SI, DI

## Geçerli Birleşimler
  [BX], [BP], [SI], [DI]
  [BX + SI], [BX + DI], [BP + SI], [BP + DI]
  Yukarıdakilerden herhangi biri + 8 bit veya 16 bit işaretli kayma: [BX + 4], [SI + var]

## Varsayılan Bölümler
  [BP + ...] varsayılan olarak SS (Yığın Bölümü) kullanır.
  Diğer tüm bellek işlenenleri varsayılan olarak DS (Veri Bölümü) kullanır.
  Açıkça değiştirmek için ES:[DI], CS:[BX], SS:[SI], DS:[BP] yazın.

## Boyut Belirteçleri
  İşlenenlerin hiçbiri yazmaç değilse BYTE PTR veya WORD PTR belirtin:
  mov byte ptr [bx], 41h
  mov word ptr [si], 1234h",
        example: None,
    },
    HelpTr {
        title: "3. Değişkenler, Diziler ve DUP",
        body: "\
# 8086 Assembly'de Veri Tanımlama

## Veri Yönergeleri
  DB - Bayt Tanımla (8 bit, 0..255 veya -128..127, ya da ASCII dizgi)
  DW - Sözcük Tanımla (16 bit, küçük uçlu: düşük bayt düşük adreste)
  DD - Çift Sözcük Tanımla (32 bit)

## Diziler ve DUP
  arr   db 10, 20, 30, 40
  buf   db 32 dup(0)         ; 32 sıfır bayt
  msg   db 'Hello!', 0Dh, 0Ah, '$'
  words dw 1000h, 2000h

## Adres ve Değer Farkı
  mov al, var        ; var içinde saklanan DEĞERİ yükler
  mov bx, offset var ; var'ın 16 bitlik OFSET adresini yükler
  lea bx, var        ; offset var ile aynıdır, [bx+si+4] için de çalışır",
        example: None,
    },
    HelpTr {
        title: "4. Yığın, Yordamlar ve Özyineleme",
        body: "\
# 8086 Yığını ve Yordamlar

Yığın SS:SP içinde bulunur ve AŞAĞI doğru (düşük adreslere) büyür.
  PUSH src  ->  SP = SP - 2;  [SS:SP] = src
  POP  dst  ->  dst = [SS:SP];  SP = SP + 2

## Yordamlar
  CALL etiket -> dönüş IP'sini yığına iter, etikete atlar
  RET         -> IP'yi yığından çeker ve CALL'dan sonrasına devam eder
  RET n       -> IP'yi çeker ve SP'ye n ekler (yığındaki bağımsız değişkenleri temizler)

## İpucu
  Emülatörde Hızlı Görünüm -> Yığın'ı açarak SP'nin (lacivert satır) ve
  BP'nin (mavi satır) her PUSH, POP, CALL ve RET'te canlı güncellendiğini izleyin.",
        example: None,
    },
    HelpTr {
        title: "5. Sayı Sistemleri ve Bayraklar",
        body: "\
# Sayı Sistemleri ve CPU Bayrakları

## emu8086'da Sabit Biçimleri
  Onluk:    123, -45, 100d
  Onaltılık: 0FFh, 1234h, 0x1A  (A-F ile başlayan onaltılık sayı 0 ile başlamalıdır)
  İkilik:   10110010b, 0b1010
  Sekizlik: 377o, 377q
  ASCII:    'A' (41h = 65)

## Durum Bayrakları (FLAGS yazmacı)
  CF (Elde)          - En anlamlı bitten taşan işaretsiz taşma/ödünç
  ZF (Sıfır)         - Sonuç 0
  SF (İşaret)        - Sonucun en anlamlı biti (ikiye tümleyende 1 = negatif)
  OF (Taşma)         - İşaretli aritmetik taşması
  PF (Eşlik)         - Düşük baytta 1 bitlerinin sayısı çiftse 1
  AF (Yardımcı Elde) - 3. bitten 4. bite elde (DAA/DAS tarafından kullanılır)
  DF (Yön)           - 0 = SI/DI artar (CLD), 1 = azalır (STD)
  IF (Kesme)         - 1 = donanım kesmeleri açık (STI/CLI)",
        example: None,
    },

    // ==================== INSTRUCTIONS ====================
    HelpTr {
        title: "MOV / XCHG / LEA - Veri Aktarımı",
        body: "\
# Veri Aktarım Komutları

## MOV hedef, kaynak
  Kaynağı hedefe kopyalar. Etkilenen bayraklar: YOK.
  Geçerli: yazmaç<-yazmaç, yazmaç<-bellek, bellek<-yazmaç, yazmaç<-sabit, bellek<-sabit, seg<-yazmaç16/bellek16.
  Geçersiz: bellek<-bellek, seg<-sabit, hedef olarak CS.

## XCHG op1, op2
  op1 ve op2 değerlerini değiştirir (yazmaç/yazmaç veya yazmaç/bellek). Bayraklar: YOK.

## LEA yazmaç16, bellek
  Belleğin 16 bitlik etkin adresini (ofset) yazmaç16'ya yükler.
  Bayraklar: YOK. Örnek: lea dx, msg",
        example: None,
    },
    HelpTr {
        title: "ADD / ADC / SUB / SBB / INC / DEC / NEG",
        body: "\
# Temel Aritmetik Komutları

## ADD hedef, kaynak   /   ADC hedef, kaynak
  ADD: hedef = hedef + kaynak
  ADC: hedef = hedef + kaynak + CF (çok sözcüklü toplama)
  Bayraklar: CF, ZF, SF, OF, PF, AF.

## SUB hedef, kaynak   /   SBB hedef, kaynak
  SUB: hedef = hedef - kaynak
  SBB: hedef = hedef - kaynak - CF (çok sözcüklü çıkarma)
  Bayraklar: CF, ZF, SF, OF, PF, AF.

## INC hedef   /   DEC hedef
  1 ekler/çıkarır. Not: CF'yi DEĞİŞTİRMEZ!
  Bayraklar: ZF, SF, OF, PF, AF.

## NEG hedef
  İkiye tümleyen ile işaret değiştirme: hedef = 0 - hedef.
  Bayraklar: CF (hedef 0 idiyse 0, değilse 1), ZF, SF, OF, PF, AF.",
        example: Some("org 100h\nmov ax, 0FFFFh\nadd ax, 2      ; AX=0001h, CF=1\nmov bx, 10\nadc bx, 0      ; BX=11 (CF eklenir)\nneg bx         ; BX=-11 (FFF5h)\nhlt\n"),
    },
    HelpTr {
        title: "MUL / IMUL / DIV / IDIV - Çarpma ve Bölme",
        body: "\
# Çarpma ve Bölme

## MUL kaynak (işaretsiz)  /  IMUL kaynak (işaretli)
  8 bit  kaynak:  AX    = AL * kaynak
  16 bit kaynak:  DX:AX = AX * kaynak
  Bayraklar: Üst yarı (AH veya DX) sıfırdan farklıysa (MUL)
             ya da alt yarının işaret genişletmesi değilse (IMUL) CF ve OF kurulur.

## DIV kaynak (işaretsiz)  /  IDIV kaynak (işaretli)
  8 bit  kaynak:  AL = AX / kaynak,        AH = AX % kaynak
  16 bit kaynak:  AX = DX:AX / kaynak,     DX = DX:AX % kaynak
  İşaretsiz 16 bit DIV'den önce DX'i her zaman temizleyin (xor dx, dx),
  işaretli 16 bit IDIV'den önce ise CWD kullanın!
  Sıfıra bölme veya bölüm taşması INT 00h'ı tetikler.",
        example: None,
    },
    HelpTr {
        title: "CMP ve Koşullu Atlamalar (JE, JNE, JG, JL, JA, JB)",
        body: "\
# Karşılaştırma ve Dallanma

## CMP op1, op2
  (op1 - op2) işlemini yapar ve op1'i DEĞİŞTİRMEDEN bayrakları kurar.
  Bayraklar: CF, ZF, SF, OF, PF, AF.

## Eşitlik Atlamaları
  JE  / JZ   - Eşitse atla (ZF = 1)
  JNE / JNZ  - Eşit değilse atla (ZF = 0)

## İşaretsiz Karşılaştırmalar (Büyük / Küçük)
  JA  / JNBE - Büyük (CF=0 ve ZF=0)
  JAE / JNB  - Büyük veya eşit (CF=0)
  JB  / JNAE - Küçük (CF=1)
  JBE / JNA  - Küçük veya eşit (CF=1 veya ZF=1)

## İşaretli Karşılaştırmalar (Büyük / Küçük)
  JG  / JNLE - Büyük (ZF=0 ve SF=OF)
  JGE / JNL  - Büyük veya eşit (SF=OF)
  JL  / JNGE - Küçük (SF!=OF)
  JLE / JNG  - Küçük veya eşit (ZF=1 veya SF!=OF)",
        example: None,
    },
    HelpTr {
        title: "AND / OR / XOR / NOT / TEST - Bit Düzeyinde Mantık",
        body: "\
# Bit Düzeyinde Mantık Komutları

## AND hedef, kaynak   - Bitleri maskeler (kaynağın 1 olduğu bitleri korur). CF=0, OF=0.
## OR  hedef, kaynak   - Bit kurar (kaynağın 1 olduğu bitleri 1 yapar). CF=0, OF=0.
## XOR hedef, kaynak   - Bitleri tersler. Yaygın kullanım: xor ax, ax (AX=0 yapar).
## NOT hedef           - Tüm bitleri tersler (bire tümleyen). Bayraklar: YOK.
## TEST op1, op2       - AND yapar, op1'i değiştirmeden ZF/SF/PF'yi kurar.

Yaygın Kullanımlar:
  and al, 0Fh     ; düşük yarım baytı ayır
  or  al, 30h     ; 0..9 rakamını ASCII '0'..'9' karakterine çevir
  test al, 1      ; AL'nin tek olup olmadığını denetle (JNZ = tek, JZ = çift)",
        example: None,
    },
    HelpTr {
        title: "SHL / SHR / SAL / SAR / ROL / ROR / RCL / RCR",
        body: "\
# Kaydırma ve Döndürme Komutları

Gerçek 8086'da sayı işleneni ya 1 ya da CL yazmacıdır (emu8086 kolaylık
için anlık sayılara da izin verir).

## Kaydırmalar
  SHL / SAL hedef, sayı - Sola kaydır (2^sayı ile çarp), 0 bit 0'a girer
  SHR hedef, sayı       - Mantıksal sağa kaydır (işaretsiz / 2^sayı), 0 en anlamlı bite girer
  SAR hedef, sayı       - Aritmetik sağa kaydır (işaretli / 2^sayı), işareti korur

## Döndürmeler
  ROL / ROR hedef, sayı - Bitleri CF olmadan döndürür
  RCL / RCR hedef, sayı - Elde Bayrağı üzerinden döndürür (9 bit veya 17 bit halka)",
        example: None,
    },
    HelpTr {
        title: "LOOP / LOOPE / LOOPNE / JCXZ",
        body: "\
# Döngü Komutları

## LOOP etiket
  CX'i 1 azaltır; CX != 0 ise etikete atlar. Bayraklar: YOK.
  Uyarı: CX 0 ile başlarsa LOOP, CX'i FFFFh'a sarar (65535 yineleme)!
  CX 0 olabiliyorsa JCXZ ile koruyun.

## LOOPE / LOOPZ etiket
  CX = CX - 1; CX != 0 VE ZF == 1 ise atlar.

## LOOPNE / LOOPNZ etiket
  CX = CX - 1; CX != 0 VE ZF == 0 ise atlar.

## JCXZ etiket
  CX == 0 ise etikete atlar.",
        example: None,
    },
    HelpTr {
        title: "Dizgi Komutları: MOVSB / STOSB / LODSB / CMPSB / SCASB + REP",
        body: "\
# Dizgi Komutları (DS:SI -> ES:DI)

Yön Bayrağı işaretçi hareketini belirler:
  CLD -> DF = 0 (SI ve DI bayt için 1, sözcük için 2 artar)
  STD -> DF = 1 (SI ve DI azalır)

## İşlemler
  MOVSB / MOVSW - [DS:SI] -> [ES:DI] kopyala
  LODSB / LODSW - [DS:SI] -> AL / AX yükle
  STOSB / STOSW - AL / AX -> [ES:DI] sakla
  CMPSB / CMPSW - [DS:SI] ile [ES:DI] karşılaştır
  SCASB / SCASW - AL / AX ile [ES:DI] karşılaştır

## Önekler (CX kez tekrarla)
  REP         - CX != 0 iken tekrarla (MOVS, STOS ile)
  REPE / REPZ - CX != 0 ve ZF == 1 iken tekrarla (CMPS, SCAS)
  REPNE/REPNZ - CX != 0 ve ZF == 0 iken tekrarla (CMPS, SCAS)",
        example: None,
    },
    HelpTr {
        title: "PUSH / POP / CALL / RET / IN / OUT / HLT",
        body: "\
# Yığın, Denetim ve Port G/Ç Komutları

## Yığın
  PUSH yazmaç16/bellek16/seg   POP yazmaç16/bellek16/seg
  PUSHF / POPF           16 bitlik FLAGS yazmacını saklar/geri yükler
  PUSHA / POPA           AX, CX, DX, BX, SP, BP, SI, DI yazmaçlarını iter/çeker

## Port G/Ç (Sanal Aygıtlar)
  IN  AL, imm8 / DX      G/Ç portundan 8 bit değer okur
  IN  AX, imm8 / DX      G/Ç portundan 16 bit değer okur
  OUT imm8 / DX, AL      G/Ç portuna 8 bit değer yazar
  OUT imm8 / DX, AX      G/Ç portuna 16 bit değer yazar

## CPU Denetimi
  HLT - İşlemcinin çalışmasını durdurur
  NOP - İşlem yok (1 bayt: 90h)",
        example: None,
    },

    // ==================== INTERRUPTS ====================
    HelpTr {
        title: "INT 21h - DOS Hizmetleri (Konsol, Dizgiler, Çıkış, Dosyalar)",
        body: "\
# INT 21h - MS-DOS Sistem Çağrıları

İşlevi AH'ye yazın, sonra INT 21h çağırın:

## Konsol G/Ç
  AH = 01h : Yankılı karakter oku -> ASCII, AL içinde döner
  AH = 02h : DL içindeki karakteri yazdır
  AH = 07h : Yankısız karakter oku -> AL
  AH = 09h : DS:DX adresindeki '$' ile biten dizgiyi yazdır
             (emu8086 uyumu: '$' 2000 bayt içinde bulunmalıdır!)
  AH = 0Ah : DS:DX adresine tamponlu satır girişi
             [DX]=en büyük uzunluk, [DX+1]=gerçek uzunluk, [DX+2..]=karakterler
  AH = 0Ch : Klavye tamponunu boşalt, sonra AL işlevini çalıştır (01h/06h/07h/08h/0Ah)

## Süreç ve Zaman
  AH = 2Ah : Tarihi al (CX=yıl, DH=ay, DL=gün)
  AH = 2Ch : Saati al (CH=saat, CL=dakika, DH=saniye, DL=1/100 sn)
  AH = 4Ch : Programı AL içindeki çıkış koduyla sonlandır

## Dosya ve Bellek Hizmetleri
  AH = 3Ch : Dosya oluştur (DS:DX=ASCIIZ yol, CX=öznitelik) -> AX=tanıtıcı
  AH = 3Dh : Dosya aç (DS:DX=yol, AL=kip) -> AX=tanıtıcı
  AH = 3Eh : Dosya kapat (BX=tanıtıcı)
  AH = 3Fh : Dosya oku (BX=tanıtıcı, CX=bayt, DS:DX=tampon) -> AX=okunan
  AH = 40h : Dosya yaz (BX=tanıtıcı, CX=bayt, DS:DX=tampon) -> AX=yazılan
  AH = 48h / 49h / 4Ah : DOS bellek bloklarını ayır / serbest bırak / yeniden boyutlandır",
        example: None,
    },
    HelpTr {
        title: "INT 10h - BIOS Video Hizmetleri (Metin ve VGA 13h Modu)",
        body: "\
# INT 10h - BIOS Video Kesmesi

## Video Kipleri
  AH = 00h, AL = 03h : 80x25 16 renkli metin kipi (video RAM B800:0000'da)
  AH = 00h, AL = 13h : 320x200 256 renkli VGA grafik (A000:0000)

## İmleç ve Metin Çıkışı
  AH = 02h : İmleç konumunu ayarla (BH=sayfa, DH=satır 0..24, DL=sütun 0..79)
  AH = 03h : İmleç konumunu al -> DH=satır, DL=sütun
  AH = 06h : Pencereyi yukarı kaydır (AL=satır, BH=öznitelik, CX=sol-üst, DX=sağ-alt)
  AH = 09h : İmleçte karakter ve öznitelik yaz (AL=karakter, BL=renk, CX=sayı)
  AH = 0Eh : Teletype çıkışı (AL=ASCII karakter, imleci ilerletir; CR/LF/BS işler)

## Grafik Pikseli (13h Modu)
  AH = 0Ch : Piksel yaz (AL=renk 0..255, CX=x, DX=y)
  AH = 0Dh : Piksel oku (CX=x, DX=y) -> AL=renk",
        example: None,
    },
    HelpTr {
        title: "INT 16h / 1Ah / 33h / 17h / 19h - Klavye, Saat, Fare",
        body: "\
# Diğer BIOS ve Sürücü Kesmeleri

## INT 16h - Klavye
  AH = 00h : Tuşa basılmasını bekle -> AL = ASCII, AH = tarama kodu
  AH = 01h : Tuş tamponunu denetle -> boşsa ZF=1, tuş hazırsa ZF=0

## INT 1Ah - Sistem Zamanlayıcısı
  AH = 00h : Gece yarısından beri saat vuruşlarını al -> CX:DX (~18,2 vuruş/sn)

## INT 33h - Fare Sürücüsü
  AX = 0000h : Fareyi sıfırla (varsa AX=FFFFh döner)
  AX = 0003h : Konum ve düğmeleri al (BX=düğmeler, CX=x, DX=y)

## INT 17h - Paralel Yazıcı
  AH = 00h : AL karakterini yazıcıya yazdır (DX=port 0)

## INT 19h - Önyükleme Yükleyicisi
  Öykünülen sistemi yeniden başlatır / yeniden yükler.",
        example: None,
    },

    // ==================== DIRECTIVES ====================
    HelpTr {
        title: "Dosya Şablonları: COM, EXE, BIN, BOOT",
        body: "\
# Çıktı Biçimleri ve emu8086 Yönergeleri

## 1. COM Programı (varsayılan)
  org 100h
  Tek 64 KB bölüm (CS=DS=ES=SS=0700h), IP=0100h'tan başlar.
  Laboratuvar ve alıştırmalar için en küçük ve en basit biçim.

## 2. EXE Programı
  data segment ... ends
  code segment ... ends
  end start
  Ayrı veri, yığın ve kod bölümlerini destekler (@DATA / @CODE).

## 3. Ham İkili (#make_bin#)
  #make_bin#
  #LOAD_SEGMENT=0500h#
  #LOAD_OFFSET=0000h#

## 4. Önyükleme Sektörü (#make_boot#)
  #make_boot#
  org 7C00h
  0000:7C00h adresine yüklenen 512 baytlık önyüklenebilir bir sektör üretir.",
        example: None,
    },
    HelpTr {
        title: "EQU / PROC / MACRO / INCLUDE / #start=...#",
        body: "\
# Assembler Yönergeleri

## Sabitler ve Simgeler
  MAX_LEN EQU 32          ; derleme zamanı sabiti (RAM kullanmaz)
  NAME \"myprog\"           ; çıktı ikilisinin adını belirler

## Yordamlar ve Makrolar
  my_fn PROC
      ...
      RET
  my_fn ENDP

  PRINT_CHAR MACRO ch
      MOV AH, 0Eh
      MOV AL, ch
      INT 10h
  ENDM

## Include Dosyaları
  INCLUDE 'emu8086.inc'   ; kitaplık makrolarını/yordamlarını ekler

## Sanal Aygıtı Otomatik Bağlama
  #start=led_display.exe#
  #start=traffic_lights.exe#
  #start=stepper_motor.exe#
  #start=thermometer.exe#
  #start=robot.exe#
  #start=printer.exe#",
        example: None,
    },

    // ==================== MEMORY & I/O ====================
    HelpTr {
        title: "1 MB 8086 Gerçek Kip Bellek Haritası",
        body: "\
# 8086 Gerçek Kip 1 MB Bellek Haritası

  0000:0000 - 0000:03FF  (1 KB)   IVT - Kesme Vektör Tablosu (256 x 4B)
  0040:0000 - 0040:00FF  (256 B)  BDA - BIOS Veri Alanı
  0700:0000 - 0700:00FF  (256 B)  PSP - Program Bölümü Öneki
  0700:0100 - 0700:FFFF  (~64 KB) Varsayılan .COM Programı ve Yığını
  A000:0000 - A000:FFFF  (64 KB)  VGA 13h Modu Grafik Çerçeve Tamponu
  B800:0000 - B800:7FFF  (32 KB)  CGA/VGA Renkli Metin Video RAM'i (80x25)
                                  hücre başına 2 bayt: [karakter, öznitelik]
  F000:0000 - FFFF:000F  (64 KB)  ROM BIOS Alanı

İpucu: Hızlı Görünüm -> Bellek'te IVT / BDA / COM / VGA / CGA / BIOS
düğmeleriyle istediğiniz bölgeye doğrudan atlayabilir, canlı RAM'i düzenlemek için
Bayt Yaz'ı kullanabilirsiniz.",
        example: None,
    },
    HelpTr {
        title: "Sanal Aygıt G/Ç Portları (LED, Trafik, Adım Motoru, Termometre, Robot)",
        body: "\
# emu8086 Sanal Aygıt G/Ç Portları

Yerleşik sanal donanımı denetlemek için IN / OUT komutlarını kullanın
(Emülatör -> Aygıtlar menüsünden açın):

  Port 199 (0C7h) - LED Ekran (OUT 199, AX ile 16 bit işaretli tamsayı)
  Port 4          - Trafik Lambaları (OUT 4, AX ile 16 bit bit maskesi)
  Port 7          - Adım Motoru (OUT 7, AL ile yarım/tam adım evresi)
  Port 125        - Termometre Algılayıcısı (IN AL, 125 sıcaklığı C olarak okur)
  Port 127        - Isıtıcı Denetimi (OUT 127, 1 = AÇIK, 0 = KAPALI)
  Port 9 / 10 / 11- Robot Komut / Veri / Durum
  Port 130        - Yazıcı (OUT 130, AL ASCII karakteri yazdırır)",
        example: Some("org 100h\n\nmov ax, 408\nout 199, ax     ; LED Ekran'da 408 göster\nmov ax, 0249h\nout 4, ax       ; Trafik Lambalarını ayarla\nhlt\n"),
    },
];
