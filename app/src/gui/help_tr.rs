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

## RetroProc'ta Hızlı Çalışma Akışı
  1. Kodu yazın veya Yeni'ye tıklayıp COM / EXE / BIN / BOOT şablonunu seçin.
  2. Derlemek ve emülatörü açmak için Öykün'e (veya Derle'ye) tıklayın.
  3. Geri Adım, İleri Adım, Çalıştır'ı kullanın ya da kırmızı kesme noktası için bir satıra tıklayın.",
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
        example: Some(r#"org 100h
mov al, 127
add al, 1         ; AL = 80h: OF=1, SF=1, CF=0
mov bl, 255
add bl, 1         ; BL = 0: CF=1, ZF=1, OF=0
mov cl, 10110010b ; 0B2h ve 178 ile aynı
mov dl, 'A'       ; 41h ve 65 ile aynı
hlt
"#),
    },
    HelpTr {
        title: "6. Sayıyı Onluk Yazdırma",
        body: "\
# Sayıyı Onluk Yazdırma

INT 21h ve INT 10h sayı değil KARAKTER yazdırır. Sayı önce basamaklarına
ayrılmalı, her basamak kendi ASCII koduna çevrilmelidir.

## Yöntem
  1. Sayıyı 10'a böl. Kalan, son basamaktır.
  2. Kalanı PUSH ile yığına at ve say.
  3. Bölüm 0 olana kadar yinele.
  4. Basamakları POP ile geri al (doğru sırada çıkarlar),
     '0' (30h) ekle ve yazdır.

## Notlar
  DIV BX, DX:AX'i böler; her bölmeden önce DX 0 olmalıdır.
  Negatif sayıda önce '-' yazdır, sonra değere NEG uygula.
  emu8086.inc içindeki PRINT_NUM aynı işi yapar.",
        example: Some(r#"org 100h
mov ax, 1234
mov bx, 10
xor cx, cx        ; basamak sayacı
split:
    xor dx, dx    ; DIV, DX:AX'i kullanır
    div bx        ; DX = son basamak
    push dx
    inc cx
    test ax, ax
    jnz split
show:
    pop dx
    add dl, '0'   ; basamak -> ASCII
    mov ah, 02h
    int 21h
    loop show
hlt
"#),
    },
    HelpTr {
        title: "7. Onaltılık ve İkilik Yazdırma",
        body: "\
# Onaltılık ve İkilik Yazdırma

Bir onaltılık basamak tam 4 bittir (yarım bayt), bu yüzden bölme gerekmez.

## Onaltılık
  Sola 4 bit döndür: en üstteki 4 bit en alta gelir.
  AND 0Fh ile maskele ve '0' ekle.
  Sonuç '9'dan büyükse 'A'..'F' için 7 daha ekle.

## İkilik
  SHL BX, 1 en üst biti CF'ye taşır.
  CF = 1 ise '1', değilse '0' yazdır. 16 kez yinele:
  next: mov dl, '0'
        shl bx, 1
        adc dl, 0      ; '0' + CF
        mov ah, 02h
        int 21h
        loop next",
        example: Some(r#"org 100h
mov bx, 0A5F0h
mov cx, 4         ; 4 onaltılık basamak
next:
    push cx
    mov cl, 4
    rol bx, cl    ; üst 4 bit -> bit 0-3
    pop cx
    mov dl, bl
    and dl, 0Fh
    add dl, '0'
    cmp dl, '9'
    jbe put
    add dl, 7     ; 'A'..'F'
put:
    mov ah, 02h
    int 21h
    loop next
hlt
"#),
    },
    HelpTr {
        title: "8. Klavyeden Sayı Okuma",
        body: "\
# Klavyeden Sayı Okuma

INT 21h / AH=01h bir tuşu ASCII olarak döndürür: 4 tuşu 4 değil 34h verir.

## Yöntem
  değer = 0
  Enter (0Dh) gelene kadar her tuş için:
      basamak = tuş - '0'
      değer = değer * 10 + basamak

## Notlar
  MUL BX sonucu DX:AX'e yazar, DX kaybolur. Orada önemli bir şey tutma.
  Kullanıcı harf yazabilecekse tuşun '0'..'9' arasında olduğunu denetle.
  16 bit 0..65535 tutar; daha büyük girdi sessizce taşar.
  emu8086.inc içindeki SCAN_NUM '-' ve Backspace'i de işler.",
        example: Some(r#"org 100h
xor bx, bx        ; BX = değer
read:
    mov ah, 01h   ; yankılı tuş okuma
    int 21h
    cmp al, 0Dh   ; Enter mı?
    je done
    sub al, '0'   ; ASCII -> basamak
    xor ah, ah
    mov cx, ax
    mov ax, 10
    mul bx        ; AX = değer * 10
    add ax, cx
    mov bx, ax
    jmp read
done:
hlt               ; 407 yazılırsa BX = 407
"#),
    },
    HelpTr {
        title: "9. Dizgi Okuma ve Değiştirme",
        body: "\
# Dizgi Okuma ve Değiştirme

## Tamponlu girdi: INT 21h / AH=0Ah
  buf db 20, ?, 20 dup('$')
  buf+0 : en büyük uzunluk (sen yazarsın, Enter dahil)
  buf+1 : yazılan karakter sayısı (DOS doldurur, Enter hariç)
  buf+2 : karakterler, ardından 0Dh

## Sonucu yazdırma
  AH=09h '$' görünce durur; metinden sonraki 0Dh de yazdırılır.
  Yerine '$' koy: buf[2 + uzunluk] = '$'.

## Büyük / küçük harf
  'a' - 'A' = 20h, yani iki hali tek bit ayırır:
  and al, 0DFh    ; büyük harfe
  or  al, 20h     ; küçük harfe
  Önce karakterin gerçekten harf olduğunu denetle.",
        example: Some(r#"org 100h
mov ah, 0Ah
mov dx, offset buf
int 21h
xor cx, cx
mov cl, buf[1]    ; yazılan uzunluk
jcxz done
mov si, offset buf + 2
upper:
    mov al, [si]
    cmp al, 'a'
    jb skip
    cmp al, 'z'
    ja skip
    and al, 0DFh  ; 5. biti sil
    mov [si], al
skip:
    inc si
    loop upper
mov byte ptr [si], '$'
mov ah, 09h
mov dx, offset buf + 2
int 21h
done:
hlt
buf db 20, ?, 20 dup('$')
"#),
    },
    HelpTr {
        title: "10. Diziler: En Büyük ve Kabarcık Sıralama",
        body: "\
# Dizilerle Çalışma

## Dizin kuralları
  Bayt dizisi   : i. eleman arr + i adresinde      (INC SI)
  Sözcük dizisi : i. eleman arr + 2 * i adresinde  (ADD SI, 2)

## En büyüğü bulma
  İlk elemanı al, daha büyüğü çıktıkça onunla değiştir.
  İşaretsiz veride JA / JB, işaretli veride JG / JL kullan.

## Kabarcık sıralama
  Komşuları karşılaştır, sıraları yanlışsa yer değiştir.
  Bir geçişten sonra en büyük eleman sondadır; n-1 geçiş yeter.
  İç içe LOOP'lar CX'i paylaşır: iç döngüden önce PUSH CX, sonra POP CX.",
        example: Some(r#"org 100h
mov cx, 4             ; n - 1 geçiş
outer:
    push cx
    mov si, offset nums
inner:
    mov al, [si]
    cmp al, [si+1]
    jbe ordered
    xchg al, [si+1]   ; komşuları değiştir
    mov [si], al
ordered:
    inc si
    loop inner
    pop cx
    loop outer
mov cx, 5
mov si, offset nums
show:
    mov dl, [si]
    add dl, '0'
    mov ah, 02h
    int 21h
    inc si
    loop show         ; 12579 yazar
hlt
nums db 5, 2, 9, 1, 7
"#),
    },
    HelpTr {
        title: "11. Doğrudan Video Belleğine Yazma",
        body: "\
# Doğrudan Video Belleğine Yazma

Metin kipinde ekran, B800:0000'da 2 baytlık hücrelerden oluşan bir dizidir.

## Hücre adresi
  ofset = (satır * 80 + sütun) * 2
  bayt 0 : ASCII karakter
  bayt 1 : öznitelik = arka plan * 16 + ön plan

## Renkler
  0 siyah    1 mavi     2 yeşil      3 camgöbeği
  4 kırmızı  5 eflatun  6 kahverengi 7 açık gri
  8..15 bunların parlak hâlidir (14 = sarı, 15 = beyaz).
  1Eh = mavi üstüne sarı, 07h = varsayılan siyah üstüne açık gri.

## Neden kullanılır
  INT 10h'tan çok daha hızlıdır ve imleç kıpırdamaz.
  STOSW karakteri (AL) ve özniteliği (AH) tek adımda yazar.",
        example: Some(r#"org 100h
mov ax, 0B800h
mov es, ax
mov di, (12*80+37)*2  ; satır 12, sütun 37
mov si, offset msg
mov ah, 1Eh           ; mavi üstüne sarı
mov cx, 5
cld
put:
    lodsb
    stosw             ; karakter + öznitelik
    loop put
hlt
msg db 'HELLO'
"#),
    },
    HelpTr {
        title: "12. Sık Yapılan Hatalar",
        body: "\
# Sık Yapılan Hatalar

## Verinin kod gibi çalışması
  DB / DW satırlarını HLT, RET veya JMP'den sonra yaz. CPU, IP nereye
  gelirse orayı çalıştırır.

## Adres yerine değer
  mov dx, msg          ; msg'nin ilk baytlarını yükler
  mov dx, offset msg   ; adresini yükler (AH=09h bunu ister)

## 16 bit DIV öncesi DX'in silinmemesi
  DIV BX, DX:AX'i böler. DX'te kalan değer yanlış sonuç ya da INT 0 verir.

## Boyutun belli olmaması
  mov [bx], 5            ; bayt mı, sözcük mü?
  mov byte ptr [bx], 5   ; belli

## Rakam ile karakterin karışması
  5 sayıdır, '5' ise 35h. Çevirmek için '0' ekle ya da çıkar.

## CMP'den sonra yanlış atlama
  JA / JB işaretsiz, JG / JL işaretli değerler içindir.
  0FFh, 1'den büyüktür (255) ama işaretli bakınca küçüktür (-1).

## LOOP sorunları
  Döngü içinde CX'in değişmesi ya da CX'in 0 ile başlaması.

## Yığının dengesiz kalması
  Yordamdaki her PUSH için RET'ten önce bir POP gerekir.",
        example: Some(r#"org 100h
mov ax, 1000
xor dx, dx            ; bu olmadan DIV yanlış olur
mov bx, 300
div bx                ; AX = 3, DX = 100
mov bx, offset cell
mov byte ptr [bx], al ; boyut açıkça belli
mov dl, [bx]
add dl, '0'           ; sayı -> karakter
mov ah, 02h
int 21h
hlt                   ; veriden önce dur
cell db ?
"#),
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
  Sıfıra bölme veya bölüm taşması INT 00h'ı tetikler.

## Bölümün Sığacağı Aralık
  DIV   8 bit: 0..255         16 bit: 0..65535
  IDIV  8 bit: -127..127      16 bit: -32767..32767 (8086'da)
  1000 / 3 AL'ye sığmaz: 16 bitlik bölen kullan.",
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
  JLE / JNG  - Küçük veya eşit (ZF=1 veya SF!=OF)

## Tek Bayrağa Bakan Atlamalar
  JC / JNC   - Elde var / yok             JS / JNS - Negatif / pozitif
  JO / JNO   - Taşma var / yok            JP / JNP - Çift / tek eşlik
  JCXZ       - CX = 0 (bayrağa değil yazmaca bakar)

## Erişim
  8086'da bu atlamalar yalnız -128..+127 bayt uzağa gider. Daha uzaktaki
  etiket için assembler ters atlamayı ve ardından bir JMP yazar.",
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
  RCL / RCR hedef, sayı - Elde Bayrağı üzerinden döndürür (9 bit veya 17 bit halka)

## Bayraklar
  CF = dışarı çıkan son bit. Kaydırmalar ZF, SF ve PF'yi de ayarlar;
  döndürmeler yalnız CF ve OF'yi değiştirir.

## Notlar
  CL ile 8086 sayının tamamını kullanır: CL = 16 veya fazlaysa SHL AX, CL
  sonucu 0'dır. 80186 ve sonrası sayının yalnız alt 5 bitini kullanır.
  SAR aşağı yuvarlar: -5 SAR 1 = -3, oysa IDIV ile 2'ye bölme -2 verir.",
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
        example: Some(r#"org 100h
mov ax, 1111h
mov bx, 2222h
push ax
push bx
pop ax            ; AX = 2222h
pop bx            ; BX = 1111h: yer değiştiler
mov cx, 5
push cx           ; yığındaki bağımsız değişken
call square       ; AX = 25
hlt
square proc
    push bp
    mov bp, sp
    mov ax, [bp+4]; [bp]=BP, [bp+2]=IP
    mul ax
    pop bp
    ret 2         ; bağımsız değişkeni de siler
square endp
"#),
    },
    HelpTr {
        title: "CBW / CWD / XLAT / LDS / LES - Dönüştürme ve Yükleme",
        body: "\
# İşaret Genişletme, Tablo Arama ve Uzak İşaretçiler

## CBW / CWD
  CBW : AL -> AX      (AL'nin 7. bitini AH'nin tamamına kopyalar)
  CWD : AX -> DX:AX   (AX'in 15. bitini DX'in tamamına kopyalar)
  IDIV'den önce kullan. İşaretsiz değerlerde onun yerine AH'yi veya DX'i sil.
  Bayraklar: YOK.

## XLAT / XLATB
  AL = [DS:BX + AL]. BX en çok 256 baytlık bir tabloyu gösterir.
  Örnek kullanım: rakamdan 7 parçalı gösterge koduna, sayıdan onaltılık
  karaktere çevirme. Bayraklar: YOK.

## LDS yazmaç16, bellek   /   LES yazmaç16, bellek
  4 baytlık uzak işaretçiyi yükler: ilk sözcük -> yazmaç16, ikinci -> DS/ES.
  Bayraklar: YOK.",
        example: Some(r#"org 100h
mov al, -5
cbw               ; AX = 0FFFBh (-5)
cwd               ; DX = 0FFFFh
mov bx, offset hexdig
mov al, 11
xlat              ; AL = hexdig[11] = 'B'
mov ah, 0Eh
int 10h
hlt
hexdig db '0123456789ABCDEF'
"#),
    },
    HelpTr {
        title: "DAA / DAS / AAA / AAS / AAM / AAD - BCD Aritmetiği",
        body: "\
# BCD (İkili Kodlanmış Onluk) Aritmetiği

Paketlenmiş BCD bir bayta iki onluk basamak koyar (47h, 47 demektir).
Paketlenmemiş BCD bir bayta tek basamak koyar (04h 07h).

## Paketlenmiş
  DAA : ADD / ADC sonrasında AL'yi düzeltir
  DAS : SUB / SBB sonrasında AL'yi düzeltir

## Paketlenmemiş
  AAA : ADD sonrasında AL'yi düzeltir, eldeyi AH'ye ekler
  AAS : SUB sonrasında AL'yi düzeltir, ödüncü AH'den alır
  AAM : MUL sonrasında AH = AL / 10, AL = AL % 10
  AAD : DIV öncesinde AL = AH * 10 + AL, AH = 0

## İpucu
  AAM, 0..99 arası bir sayıyı tek komutla iki basamağa ayırır.
  İki basamağı da ASCII'ye çevirmek için AX'e 3030h ekle.",
        example: Some(r#"org 100h
mov al, 47h
add al, 35h       ; AL = 7Ch
daa               ; AL = 82h (47 + 35 = 82)
mov al, 7
mov bl, 8
mul bl            ; AX = 56
aam               ; AH = 5, AL = 6
add ax, 3030h     ; iki ASCII basamak
mov bx, ax
mov ah, 02h
mov dl, bh
int 21h
mov dl, bl
int 21h
hlt
"#),
    },
    HelpTr {
        title: "CLC / STC / CMC / CLD / STD / CLI / STI / LAHF / SAHF - Bayraklar",
        body: "\
# Bayrak Denetim Komutları

  CLC / STC / CMC : CF = 0 / CF = 1 / CF = CF'nin tersi
  CLD / STD       : DF = 0 (dizgi komutları ileri) / DF = 1 (geri)
  CLI / STI       : IF = 0 (donanım kesmeleri kapalı) / IF = 1 (açık)
  LAHF            : AH = FLAGS'ın alt baytı (SF ZF - AF - PF - CF)
  SAHF            : FLAGS'ın alt baytı = AH
  PUSHF / POPF    : 16 bitin tamamını sakla / geri yükle

## Kullanım
  Yordamdan hata bildirmenin alışılmış yolu CF'dir:
  başarıda RET'ten önce CLC, hatada STC; çağıran taraf JC ile bakar.
  DOS dosya işlevleri tam olarak böyle çalışır.

## Tek bir bayrağı okuma
  PUSHF + POP AX bütün bayrakları verir: bit 0 CF, 2 PF, 4 AF, 6 ZF, 7 SF,
  8 TF, 9 IF, 10 DF, 11 OF.",
        example: Some(r#"org 100h
mov al, 12
call check_digit
jc bad            ; CF = 1: rakam değil
mov dl, 'Y'
jmp show
bad:
mov dl, 'N'
show:
mov ah, 02h
int 21h
hlt
check_digit proc  ; AL 0..9 ise CF = 0
    cmp al, 9
    ja fail
    clc
    ret
fail:
    stc
    ret
check_digit endp
"#),
    },
    HelpTr {
        title: "JMP / CALL / RET / INT / IRET - Program Akışı",
        body: "\
# Koşulsuz Program Akışı

## JMP hedef
  Kısa  : 2 bayt, -128..+127 bayt uzağa gider
  Yakın : 3 bayt, aynı bölümde her yere gider
  Uzak  : 5 bayt, JMP bölüm:ofset CS'yi de değiştirir
  Kısa mı yakın mı olacağını assembler seçer.

## CALL / RET
  Yakın CALL yığına IP'yi atar; RET geri alır.
  Uzak CALL yığına CS ve IP'yi atar; RETF ile dönülür.
  RET n ayrıca n bayt bağımsız değişkeni yığından siler.

## INT n / IRET
  INT yığına FLAGS, CS, IP atar, sonra 0000:n*4'teki adrese atlar.
  IRET üçünü de geri alır. INTO yalnız OF = 1 ise INT 4'ü çağırır.

## Dolaylı atlamalar
  jmp bx            ; adres BX'te
  call table[bx]    ; adres bellekte: atlama tablosu
  Tablo elemanları sözcüktür, yani BX = sıra * 2.",
        example: Some(r#"org 100h
mov bx, 1         ; seçim: 0 veya 1
shl bx, 1         ; tablo elemanları sözcük
call table[bx]
hlt
show_a:
    mov dl, 'A'
    jmp print
show_b:
    mov dl, 'B'
print:
    mov ah, 02h
    int 21h
    ret
table dw offset show_a, offset show_b
"#),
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
  AH = 48h / 49h / 4Ah : DOS bellek bloklarını ayır / serbest bırak / yeniden boyutlandır

## Daha Az Kullanılanlar
  AH = 05h : DL'yi yazıcıya gönder
  AH = 06h : Doğrudan konsol G/Ç (DL = FFh okur: tuş yoksa ZF = 1)
  AH = 0Bh : Girdi durumu -> tuş bekliyorsa AL = FFh, yoksa 00h
  AH = 0Eh / 19h : Varsayılan sürücüyü seç / al (0 = A:, 1 = B:)
  AH = 25h / 35h : Kesme vektörünü ayarla / al
  AH = 41h / 42h / 56h : Dosya sil / konumlan / yeniden adlandır",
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
  AH = 0Dh : Piksel oku (CX=x, DX=y) -> AL=renk

## Diğer İşlevler
  AH = 01h : İmleç biçimini ayarla (CH=ilk çizgi, CL=son çizgi; CH=20h gizler)
  AH = 05h : Görüntü sayfasını seç (AL=sayfa 0..7)
  AH = 07h : Pencereyi aşağı kaydır (yazmaçlar AH=06h ile aynı)
  AH = 08h : İmleçteki karakteri ve özniteliği oku -> AL=karakter, AH=öznitelik
  AH = 13h : Dizgi yaz (ES:BP=metin, CX=uzunluk, DH/DL=satır/sütun)
  AL = 0 ile kaydırmak pencerenin tamamını temizler.",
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
        example: Some(r#"org 100h
again:
    mov ah, 00h   ; tuş bekle
    int 16h
    cmp al, 27    ; Esc bitirir
    je done
    mov ah, 0Eh   ; tuşu göster
    int 10h
    jmp again
done:
hlt
"#),
    },
    HelpTr {
        title: "INT 21h Dosyaları: Oluşturma, Yazma, Okuma",
        body: "\
# Dosyalarla Çalışma (INT 21h)

## Çağrı sırası
  3Ch oluştur  veya  3Dh aç  -> AX = tanıtıcı (BX'te sakla)
  40h yaz      /     3Fh oku -> AX = yazılan / okunan bayt
  3Eh kapat

## Açma kipleri (AH = 3Dh, AL = kip)
  0 okuma, 1 yazma, 2 okuma ve yazma

## Diğer işlevler
  41h : Dosya sil (DS:DX = yol)
  42h : Dosya konumunu taşı (AL = 0 baş, 1 şu an, 2 son; CX:DX = ofset)
  43h : Öznitelik al / ayarla
  56h : Yeniden adlandır (DS:DX = eski, ES:DI = yeni)
  39h / 3Ah / 3Bh : Dizin oluştur / sil / değiştir
  47h : Geçerli dizini al

## Hatalar
  CF = 1 başarısızlık demektir, kod AX'tedir:
  2 dosya yok, 3 yol yok, 5 erişim engellendi, 6 geçersiz tanıtıcı.

## Notlar
  Yollar '$' ile değil 0 baytı ile biter. Adlar 8.3 biçimindedir (DATA.TXT).
  AH = 3Ch var olan dosyayı sormadan boşaltır.",
        example: Some(r#"org 100h
mov ah, 3Ch       ; oluştur
xor cx, cx
mov dx, offset fname
int 21h
jc error
mov bx, ax        ; tanıtıcı
mov ah, 40h       ; 5 bayt yaz
mov cx, 5
mov dx, offset text
int 21h
mov ah, 3Eh       ; kapat
int 21h
mov ax, 3D00h     ; okumak için aç
mov dx, offset fname
int 21h
jc error
mov bx, ax
mov ah, 3Fh       ; 5 bayt oku
mov cx, 5
mov dx, offset buf
int 21h
mov ah, 3Eh
int 21h
mov ah, 09h
mov dx, offset buf
int 21h
hlt
error:
mov ah, 02h
mov dl, 'E'
int 21h
hlt
fname db 'DATA.TXT', 0
text  db 'SAVED'
buf   db 6 dup('$')
"#),
    },
    HelpTr {
        title: "VGA Grafik: Piksel ve Çizgi (13h Kipi)",
        body: "\
# VGA 13h Kipinde Çizim

13h kipi 320x200 ve 256 renklidir, her piksel bir bayttır.

## Çizmenin iki yolu
  INT 10h / AH=0Ch : AL = renk, CX = x, DX = y (basit, yavaş)
  A000:0000'daki bellek : ofset = y * 320 + x (hızlı)

## İlk 16 renk
  0 siyah  1 mavi  2 yeşil  3 camgöbeği  4 kırmızı  5 eflatun
  6 kahverengi  7 gri  8..15 parlak hâlleri (12 = parlak kırmızı,
  14 = sarı, 15 = beyaz)

## Metin kipine dönüş
  mov ax, 0003h
  int 10h

Yatay çizgi: CX'i artır. Dikey çizgi: DX'i artır.",
        example: Some(r#"org 100h
mov ax, 0013h     ; 320x200, 256 renk
int 10h
mov cx, 10        ; x
mov dx, 50        ; y
line:
    mov ah, 0Ch
    mov al, 12    ; parlak kırmızı
    int 10h
    inc cx
    cmp cx, 110
    jb line
mov ax, 0A000h    ; aynı işi bellekten yap
mov es, ax
mov di, 60*320+10
mov al, 14        ; sarı
mov cx, 100
cld
rep stosb
hlt
"#),
    },
    HelpTr {
        title: "Fare: Konum ve Tıklama (INT 33h)",
        body: "\
# Fare Kullanımı (INT 33h)

  AX = 0000h : Sıfırla -> fare varsa AX = FFFFh, BX = düğme sayısı
  AX = 0001h : İmleci göster
  AX = 0002h : İmleci gizle
  AX = 0003h : Oku -> BX = düğmeler, CX = x, DX = y
  AX = 0004h : İmleci CX, DX konumuna taşı

## BX'teki düğmeler
  bit 0 = sol, bit 1 = sağ
  test bx, 1      ; sol düğme basılı mı?

## Notlar
  13h kipinde x iki katıdır: piksel x = CX / 2.
  İmlecin altına çizmeden önce onu gizle, sonra yeniden göster.",
        example: Some(r#"org 100h
mov ax, 0         ; sıfırla
int 33h
cmp ax, 0FFFFh
jne done
mov ax, 1         ; imleci göster
int 33h
wait_click:
    mov ax, 3     ; BX düğmeler, CX x, DX y
    int 33h
    test bx, 1    ; sol düğme mi?
    jz wait_click
mov ax, 2         ; imleci gizle
int 33h
mov ah, 0Eh
mov al, '!'
int 10h
done:
hlt
"#),
    },
    HelpTr {
        title: "Kendi Kesme İşleyicini Yazma",
        body: "\
# Kendi Kesme İşleyicini Yazma

0000:0000'daki tabloda her biri 4 baytlık 256 uzak adres vardır:
  0000:n*4     : işleyicinin ofseti
  0000:n*4 + 2 : işleyicinin bölümü

## Kurma
  Tabloya kendin yaz (aşağıdaki örnek) ya da DOS'a yaptır:
  AH = 25h : AL = numara, DS:DX = yeni işleyici
  AH = 35h : AL = numara -> ES:BX = eski işleyici (sakla, çıkışta geri koy)

## İşleyici kuralları
  Değiştirdiğin her yazmacı sakla (PUSH / POP).
  RET ile değil IRET ile dön: yığında FLAGS da vardır.
  INT, IF'yi siler; donanım kesmeleri IRET veya STI'ye kadar bekler.

## Numaralar
  INT 0  : bölme hatası. 8086'da saklanan IP, DIV'den SONRAKİ komuttur;
           IRET doğrudan devam eder.
  INT 1  : tek adım        INT 3 : kesme noktası   INT 4 : INTO
  60h-67h: kendi programların için boştur.",
        example: Some(r#"org 100h
xor ax, ax
mov es, ax        ; ES = 0: vektör tablosu
mov word ptr es:[0], offset on_div0
mov word ptr es:[2], cs
mov ax, 10
mov bl, 0
div bl            ; sıfıra bölme -> INT 0
mov ah, 0Eh
mov al, 'K'       ; IRET'ten sonra çalışır
int 10h
hlt
on_div0:
    push ax
    mov ah, 0Eh
    mov al, '!'
    int 10h
    pop ax
    iret
"#),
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
        example: Some(r#"data segment
    msg db 'Hello from EXE$'
ends
stack segment
    dw 128 dup(0)
ends
code segment
start:
    mov ax, data  ; DS kendiliğinden ayarlanmaz
    mov ds, ax
    mov ah, 09h
    lea dx, msg
    int 21h
    mov ax, 4C00h ; çıkış, kod 0
    int 21h
ends
end start
"#),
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
        example: Some(r#"org 100h
COUNT equ 3
print_char macro c
    mov ah, 0Eh
    mov al, c
    int 10h
endm
mov cx, COUNT
next:
    print_char '*'; 3 komuta açılır
    loop next
call newline
print_char '#'
hlt
newline proc
    print_char 0Dh
    print_char 0Ah
    ret
newline endp
"#),
    },
    HelpTr {
        title: "emu8086.inc Kitaplığı (PRINT, SCAN_NUM, PRINT_NUM ...)",
        body: "\
# emu8086.inc Kitaplığı

Dosyanın başına INCLUDE 'emu8086.inc' yaz.

## Makrolar (hazır)
  PUTC 'A'            : tek karakter yazar
  PRINT 'metin'       : metin yazar
  PRINTN 'metin'      : metin yazar ve yeni satıra geçer
  GOTOXY sütun, satır : imleci taşır
  CURSOROFF / CURSORON: metin imlecini gizler / gösterir

## Yordamlar (CALL ad; END'den önce DEFINE_ad ekle)
  SCAN_NUM      : işaretli sayı okur -> CX
  PRINT_NUM     : AX'i işaretli yazar (DEFINE_PRINT_NUM_UNS da gerekir)
  PRINT_NUM_UNS : AX'i işaretsiz yazar
  GET_STRING    : DS:DI'ye metin okur, DX = tampon boyutu, 0 ile biter
  PRINT_STRING  : DS:SI'deki 0 ile biten metni yazar
  PTHIS         : CALL'dan sonra yazılan, 0 ile biten metni yazar
  CLEAR_SCREEN  : ekranı temizler

## Notlar
  Makrolar her kullanımda koda kopyalanır; hata ayıklarken üzerinden atla.
  DEFINE_ satırları CPU'nun ulaşmadığı yerde, RET'ten sonra olmalıdır.",
        example: Some(r#"include 'emu8086.inc'
org 100h
print 'Number: '
call scan_num     ; CX = sayı
printn ''
mov ax, cx
add ax, ax
print 'Double: '
call print_num    ; AX'i yazar
ret
define_scan_num
define_print_num
define_print_num_uns
end
"#),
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
        example: Some(r#"org 100h
mov ax, 0B800h
mov es, ax
mov byte ptr es:[0], 'A'   ; ilk ekran hücresi
mov byte ptr es:[1], 1Eh   ; mavi üstüne sarı
mov ax, 0040h
mov es, ax
mov bx, es:[13h]           ; BDA: KB olarak bellek boyutu
hlt
"#),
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
