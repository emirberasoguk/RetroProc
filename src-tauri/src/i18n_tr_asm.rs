//! English -> Turkish strings for 8086 help and assembly views. See `i18n_tr.rs` for the rules.

pub static TABLE: &[(&str, &str)] = &[
    (
        "{} comes from emu8086.inc: put include 'emu8086.inc' at the top",
        "{} emu8086.inc içindedir: en üste include 'emu8086.inc' yazın",
    ),
    (
        "CALL {} needs the line DEFINE_{} before END",
        "CALL {} için END satırından önce DEFINE_{} satırı gerekir",
    ),
    (
        "{} has no RET at the end: execution runs on into the code below it",
        "{} sonunda RET yok: çalışma aşağıdaki koda devam eder",
    ),
    (
        "The program does not end here: add RET, INT 20h or MOV AH, 4Ch / INT 21h",
        "Program burada bitmiyor: RET, INT 20h ya da MOV AH, 4Ch / INT 21h ekleyin",
    ),
    (
        "The program starts with data, which would run as code: put the data after the code, or JMP over it",
        "Program veriyle başlıyor ve bu veri kod gibi çalışır: veriyi kodun arkasına koyun ya da üstünden JMP ile atlayın",
    ),
    (
        "Execution runs on into procedure {} below: end the code before it with RET, INT 20h or JMP",
        "Çalışma aşağıdaki {} yordamının içine giriyor: ondan önceki kodu RET, INT 20h ya da JMP ile bitirin",
    ),
    (
        "INT 21h but AH was never set: the function number goes in AH",
        "INT 21h var ama AH'ye hiç değer verilmemiş: işlev numarası AH'ye yazılır",
    ),
    (
        "{} has no '$' at the end, so INT 21h / AH=9 prints past it",
        "{} sonunda '$' yok, bu yüzden INT 21h / AH=9 metnin ötesini de yazar",
    ),
    (
        "16-bit {} divides DX:AX, and DX still holds the last remainder: clear it with XOR DX, DX",
        "16 bitlik {} DX:AX'i böler, DX'te ise hâlâ önceki kalan var: XOR DX, DX ile sıfırlayın",
    ),
    (
        "16-bit {} divides DX:AX, and DX still holds an address: clear it with XOR DX, DX",
        "16 bitlik {} DX:AX'i böler, DX'te ise hâlâ bir adres var: XOR DX, DX ile sıfırlayın",
    ),
    (
        "8-bit {} divides AX, and AH still holds the last remainder: clear it with MOV AH, 0",
        "8 bitlik {} AX'i böler, AH'de ise hâlâ önceki kalan var: MOV AH, 0 ile sıfırlayın",
    ),
    (
        "CX is 0 here, so LOOP runs 65536 times: save CX with PUSH/POP around the inner loop",
        "CX burada 0, LOOP 65536 kez döner: iç döngünün çevresinde CX'i PUSH/POP ile saklayın",
    ),
    (
        "LOOP counts with CX, but CX was never set",
        "LOOP, CX ile sayar ama CX'e hiç değer verilmemiş",
    ),
    (
        "RET with {} pushed value(s) still on the stack: it returns to a wrong address. Add the missing POP",
        "RET'e gelindiğinde yığında {} değer kalmış: yanlış adrese döner. Eksik POP'u ekleyin",
    ),
    (
        "{} POP too many before RET: the return address is gone",
        "RET'ten önce {} POP fazla: dönüş adresi kaybolmuş",
    ),
    (
        "{} is in the data segment, but DS is never set: MOV AX, data / MOV DS, AX",
        "{} veri segmentinde ama DS hiç ayarlanmamış: MOV AX, data / MOV DS, AX",
    ),
    (
        "{} uses ES:DI, but ES is never set: MOV AX, data / MOV ES, AX",
        "{} ES:DI kullanır ama ES hiç ayarlanmamış: MOV AX, data / MOV ES, AX",
    ),
    (
        "This line never runs: the {} above always leaves, and no label is here",
        "Bu satır hiç çalışmaz: üstteki {} her zaman başka yere gider ve burada etiket yok",
    ),
    (
        "DOS program without ORG 100h: it is assembled as .bin, not as .com",
        "ORG 100h olmayan DOS programı: .com değil .bin olarak derlenir",
    ),
    ("COM program skeleton", "COM programı iskeleti"),
    ("EXE program skeleton (data, stack, code segments)", "EXE programı iskeleti (veri, yığın, kod segmentleri)"),
    ("Program with emu8086.inc (read and print numbers)", "emu8086.inc ile program (sayı oku ve yazdır)"),
    ("Device: LED display", "Aygıt: LED gösterge"),
    ("Device: traffic lights", "Aygıt: trafik ışıkları"),
    ("Device: stepper motor", "Aygıt: step motor"),
    ("Device: thermometer and heater", "Aygıt: termometre ve ısıtıcı"),
    ("Device: robot", "Aygıt: robot"),
    ("Device: printer", "Aygıt: yazıcı"),
    ("Print a text with INT 21h", "INT 21h ile metin yazdır"),
    ("Print one character with INT 21h", "INT 21h ile bir karakter yazdır"),
    ("Read one key with INT 21h", "INT 21h ile bir tuş oku"),
    ("Print a new line with INT 21h", "INT 21h ile yeni satıra geç"),
    ("Procedure that saves its registers", "Yazmaçlarını saklayan yordam"),
    ("Loop with CX", "CX ile döngü"),
    ("Nested loop (CX saved on the stack)", "İç içe döngü (CX yığında saklanır)"),
    ("Print AX as a decimal number", "AX'i onluk sayı olarak yazdır"),
    ("Macro with a parameter", "Parametreli makro"),
];
