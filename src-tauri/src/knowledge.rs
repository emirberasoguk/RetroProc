//! Reference texts about the 8086 and emu8086, in English and Turkish.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    En,
    Tr,
}

impl Locale {
    pub fn from_env_or_default() -> Self {
        match std::env::var("EMU8086_LSP_LOCALE")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "tr" | "tr_tr" | "tr-tr" => Self::Tr,
            _ => Self::En,
        }
    }

    /// Follows the interface language.
    pub fn current() -> Self {
        if crate::i18n::is_tr() {
            Self::Tr
        } else {
            Self::En
        }
    }
}

pub const INSTRUCTIONS: &[&str] = &[
    "MOV", "XCHG", "LEA", "LDS", "LES", "PUSH", "POP", "PUSHA", "POPA", "PUSHF", "POPF", "ADD",
    "ADC", "SUB", "SBB", "INC", "DEC", "NEG", "CMP", "MUL", "IMUL", "DIV", "IDIV", "CBW", "CWD",
    "DAA", "DAS", "AAA", "AAS", "AAM", "AAD", "AND", "OR", "XOR", "NOT", "TEST", "SHL", "SAL",
    "SHR", "SAR", "ROL", "ROR", "RCL", "RCR", "JMP", "JZ", "JE", "JNZ", "JNE", "JC", "JNC", "JB",
    "JNAE", "JAE", "JNB", "JA", "JNBE", "JBE", "JNA", "JL", "JNGE", "JGE", "JNL", "JG", "JNLE",
    "JLE", "JNG", "JS", "JNS", "JO", "JNO", "JP", "JPE", "JNP", "JPO", "JCXZ", "LOOP", "LOOPE",
    "LOOPZ", "LOOPNE", "LOOPNZ", "CALL", "RET", "RETF", "INT", "INTO", "IRET", "IN", "OUT", "HLT",
    "NOP", "WAIT", "LOCK", "CLC", "STC", "CMC", "CLD", "STD", "CLI", "STI", "LAHF", "SAHF",
    "XLAT", "REP", "REPE", "REPZ", "REPNE", "REPNZ", "MOVSB", "MOVSW", "STOSB", "STOSW", "LODSB",
    "LODSW", "SCASB", "SCASW", "CMPSB", "CMPSW", "FINIT", "FNINIT", "FLD", "FILD", "FST", "FSTP",
    "FIST", "FISTP", "FADD", "FSUB", "FMUL", "FDIV", "FCOM", "FCOMP", "FXCH", "FSQRT", "FSIN",
    "FCOS", "FLDZ", "FLD1", "FLDPI", "FWAIT",
];

pub const REGISTERS: &[&str] = &[
    "AX", "BX", "CX", "DX", "AH", "AL", "BH", "BL", "CH", "CL", "DH", "DL", "SI", "DI", "BP",
    "SP", "CS", "DS", "ES", "SS", "IP", "FLAGS",
];

pub const DIRECTIVES: &[&str] = &[
    "ORG", "DB", "DW", "DD", "EQU", "PROC", "ENDP", "MACRO", "ENDM", "LOCAL", "SEGMENT", "ENDS",
    "ASSUME", "END", "EVEN", "ALIGN", "OFFSET", "PTR", "BYTE", "WORD", "DWORD", "NEAR", "FAR",
    "SHORT", "DUP", "INCLUDE", "MODEL", "STACK", "DATA", "CODE", "STARTUP", "EXIT",
];

pub const MACROS: &[&str] = &[
    "PRINT",
    "PRINTN",
    "PUTC",
    "GOTOXY",
    "GET_STRING",
    "PRINT_STRING",
    "CLEAR_SCREEN",
    "SCAN_NUM",
    "PRINT_NUM",
    "PRINT_NUM_UNS",
    "DEFINE_GET_STRING",
    "DEFINE_PRINT_STRING",
    "DEFINE_CLEAR_SCREEN",
    "DEFINE_SCAN_NUM",
    "DEFINE_PRINT_NUM",
    "DEFINE_PRINT_NUM_UNS",
];

pub struct InterruptInfo {
    pub num: u8,
    pub label: &'static str,
    pub en: &'static str,
    pub tr: &'static str,
}

pub const INTERRUPTS: &[InterruptInfo] = &[
    InterruptInfo {
        num: 0x10,
        label: "10h",
        en: "BIOS Video Services (AH=00h mode, 02h cursor, 09h/0Eh char out)",
        tr: "BIOS Video Servisleri (AH=00h mod, 02h imleç, 09h/0Eh karakter yaz)",
    },
    InterruptInfo {
        num: 0x16,
        label: "16h",
        en: "BIOS Keyboard Services (AH=00h read key, 01h check key)",
        tr: "BIOS Klavye Servisleri (AH=00h tuş oku, 01h tuş kontrolü)",
    },
    InterruptInfo {
        num: 0x20,
        label: "20h",
        en: "DOS Terminate Program (COM)",
        tr: "DOS Programı Sonlandır (COM)",
    },
    InterruptInfo {
        num: 0x21,
        label: "21h",
        en: "DOS Function Dispatcher (select function in AH)",
        tr: "DOS Fonksiyon Çağrısı (fonksiyon AH ile seçilir)",
    },
];

pub struct DosSubfunction {
    pub ah: u8,
    pub code: &'static str,
    pub en: &'static str,
    pub tr: &'static str,
}

pub const INT21H_FUNCTIONS: &[DosSubfunction] = &[
    DosSubfunction {
        ah: 0x01,
        code: "01h",
        en: "Read character from STDIN with echo -> AL",
        tr: "Klavyeden yankılı karakter oku -> AL",
    },
    DosSubfunction {
        ah: 0x02,
        code: "02h",
        en: "Write character in DL to STDOUT",
        tr: "DL içindeki karakteri ekrana yaz",
    },
    DosSubfunction {
        ah: 0x06,
        code: "06h",
        en: "Direct console I/O (DL=FFh read, else write DL)",
        tr: "Doğrudan konsol G/Ç (DL=FFh oku, değilse DL yaz)",
    },
    DosSubfunction {
        ah: 0x07,
        code: "07h",
        en: "Direct character input without echo -> AL",
        tr: "Yankısız doğrudan karakter girişi -> AL",
    },
    DosSubfunction {
        ah: 0x08,
        code: "08h",
        en: "Character input without echo (checks Ctrl-C) -> AL",
        tr: "Yankısız karakter girişi (Ctrl-C denetimli) -> AL",
    },
    DosSubfunction {
        ah: 0x09,
        code: "09h",
        en: "Print '$'-terminated string at DS:DX",
        tr: "DS:DX adresindeki '$' ile biten metni yazdır",
    },
    DosSubfunction {
        ah: 0x0A,
        code: "0Ah",
        en: "Buffered keyboard input into DS:DX",
        tr: "DS:DX tamponuna satır girişi oku",
    },
    DosSubfunction {
        ah: 0x0B,
        code: "0Bh",
        en: "Check STDIN status (AL=FFh if char ready, 00h if not)",
        tr: "Klavye tampon durumu (hazırsa AL=FFh, değilse 00h)",
    },
    DosSubfunction {
        ah: 0x2A,
        code: "2Ah",
        en: "Get system date (CX=year, DH=month, DL=day, AL=weekday)",
        tr: "Sistem tarihini al (CX=yıl, DH=ay, DL=gün, AL=haftanın günü)",
    },
    DosSubfunction {
        ah: 0x2C,
        code: "2Ch",
        en: "Get system time (CH=hour, CL=min, DH=sec, DL=1/100s)",
        tr: "Sistem saatini al (CH=saat, CL=dakika, DH=saniye, DL=salise)",
    },
    DosSubfunction {
        ah: 0x3C,
        code: "3Ch",
        en: "Create/truncate file (DS:DX=ASCIIZ, CX=attr) -> AX=handle",
        tr: "Dosya oluştur/sıfırla (DS:DX=ASCIIZ, CX=öznitelik) -> AX=tanıtıcı",
    },
    DosSubfunction {
        ah: 0x3D,
        code: "3Dh",
        en: "Open existing file (DS:DX=ASCIIZ, AL=mode) -> AX=handle",
        tr: "Var olan dosyayı aç (DS:DX=ASCIIZ, AL=mod) -> AX=tanıtıcı",
    },
    DosSubfunction {
        ah: 0x3E,
        code: "3Eh",
        en: "Close file handle in BX",
        tr: "BX içindeki dosya tanıtıcısını kapat",
    },
    DosSubfunction {
        ah: 0x3F,
        code: "3Fh",
        en: "Read CX bytes from handle BX into DS:DX -> AX=bytes read",
        tr: "BX tanıtıcısından DS:DX adresine CX bayt oku -> AX=okunan",
    },
    DosSubfunction {
        ah: 0x40,
        code: "40h",
        en: "Write CX bytes from DS:DX to handle BX -> AX=bytes written",
        tr: "DS:DX adresinden BX tanıtıcısına CX bayt yaz -> AX=yazılan",
    },
    DosSubfunction {
        ah: 0x4C,
        code: "4Ch",
        en: "Terminate process with return code in AL",
        tr: "Programı AL dönüş koduyla sonlandır",
    },
];

/// Functions of INT 10h and INT 16h: interrupt, AH, English, Turkish.
pub const BIOS_FUNCTIONS: &[(u8, u8, &str, &str)] = &[
    (0x10, 0x00, "Set video mode AL", "Video modunu AL yap"),
    (0x10, 0x01, "Set cursor shape CH..CL", "İmleç biçimini CH..CL yap"),
    (0x10, 0x02, "Move cursor to row DH, column DL", "İmleci DH satırına, DL sütununa taşı"),
    (0x10, 0x03, "Read cursor position -> DH, DL", "İmleç konumunu oku -> DH, DL"),
    (0x10, 0x05, "Select display page AL", "Görüntü sayfası AL'yi seç"),
    (0x10, 0x06, "Scroll window up AL lines", "Pencereyi AL satır yukarı kaydır"),
    (0x10, 0x07, "Scroll window down AL lines", "Pencereyi AL satır aşağı kaydır"),
    (0x10, 0x08, "Read character and color at cursor -> AL, AH", "İmleçteki karakter ve rengi oku -> AL, AH"),
    (0x10, 0x09, "Write character AL in color BL, CX times", "AL karakterini BL renginde CX kez yaz"),
    (0x10, 0x0A, "Write character AL, CX times", "AL karakterini CX kez yaz"),
    (0x10, 0x0C, "Draw pixel AL at CX, DX", "CX, DX noktasına AL renginde piksel koy"),
    (0x10, 0x0D, "Read pixel at CX, DX -> AL", "CX, DX noktasındaki pikseli oku -> AL"),
    (0x10, 0x0E, "Write character AL and move the cursor", "AL karakterini yaz, imleci ilerlet"),
    (0x10, 0x13, "Write string at ES:BP", "ES:BP adresindeki metni yaz"),
    (0x16, 0x00, "Wait for a key -> AL", "Tuş bekle -> AL"),
    (0x16, 0x01, "Check for a key -> ZF", "Tuş basılı mı bak -> ZF"),
];

/// What `INT int` with this AH does.
pub fn lookup_service(int: u8, ah: u8, locale: Locale) -> Option<&'static str> {
    if int == 0x21 {
        return lookup_int21h(ah, locale);
    }
    BIOS_FUNCTIONS.iter().find(|f| (f.0, f.1) == (int, ah)).map(|f| if locale == Locale::Tr { f.3 } else { f.2 })
}

pub struct VirtualPort {
    pub port: u16,
    pub en: &'static str,
    pub tr: &'static str,
}

pub const VIRTUAL_PORTS: &[VirtualPort] = &[
    VirtualPort {
        port: 4,
        en: "Traffic Lights (word bitmask)",
        tr: "Trafik Işıkları (16-bit maske)",
    },
    VirtualPort {
        port: 7,
        en: "Stepper Motor (half/full step control)",
        tr: "Step Motor (yarım/tam adım kontrolü)",
    },
    VirtualPort {
        port: 9,
        en: "Robot (commands & sensor status)",
        tr: "Robot (komut ve sensör durumu)",
    },
    VirtualPort {
        port: 110,
        en: "Simple I/O Input Port",
        tr: "Basit G/Ç Giriş Portu",
    },
    VirtualPort {
        port: 112,
        en: "Simple I/O Output Port",
        tr: "Basit G/Ç Çıkış Portu",
    },
    VirtualPort {
        port: 125,
        en: "Thermometer Temperature (signed byte C)",
        tr: "Termometre Sıcaklık (işaretli bayt C)",
    },
    VirtualPort {
        port: 127,
        en: "Thermometer Heater Control (0=off, 1=on)",
        tr: "Termometre Isıtıcı Kontrolü (0=kapalı, 1=açık)",
    },
    VirtualPort {
        port: 130,
        en: "Printer Output Port",
        tr: "Yazıcı Çıkış Portu",
    },
    VirtualPort {
        port: 199,
        en: "LED Display (signed/unsigned 16-bit)",
        tr: "LED Ekran (işaretli/işaretsiz 16-bit)",
    },
];

pub fn lookup_int21h(ah: u8, locale: Locale) -> Option<&'static str> {
    INT21H_FUNCTIONS.iter().find(|f| f.ah == ah).map(|f| match locale {
        Locale::En => f.en,
        Locale::Tr => f.tr,
    })
}

pub fn lookup_interrupt(num: u8, locale: Locale) -> Option<&'static str> {
    INTERRUPTS.iter().find(|i| i.num == num).map(|i| match locale {
        Locale::En => i.en,
        Locale::Tr => i.tr,
    })
}

pub fn lookup_port(port: u16, locale: Locale) -> Option<&'static str> {
    VIRTUAL_PORTS
        .iter()
        .find(|p| p.port == port)
        .map(|p| match locale {
            Locale::En => p.en,
            Locale::Tr => p.tr,
        })
}

pub fn is_instruction(word: &str) -> bool {
    let up = word.to_ascii_uppercase();
    INSTRUCTIONS.contains(&up.as_str())
}

/// Conditional jumps and loops: they take a label.
pub fn is_jump(upper: &str) -> bool {
    upper.starts_with("LOOP") || (upper.starts_with('J') && upper != "JMP" && INSTRUCTIONS.contains(&upper))
}

pub fn is_register(word: &str) -> bool {
    let up = word.to_ascii_uppercase();
    REGISTERS.contains(&up.as_str())
}

pub fn is_directive(word: &str) -> bool {
    let up = word.to_ascii_uppercase();
    DIRECTIVES.contains(&up.as_str())
}

pub fn is_macro(word: &str) -> bool {
    let up = word.to_ascii_uppercase();
    MACROS.contains(&up.as_str())
}

pub fn is_reserved(word: &str) -> bool {
    is_instruction(word) || is_register(word) || is_directive(word) || is_macro(word)
}

/// The description alone, for an upper case word.
pub fn plain_doc(up: &str, locale: Locale) -> Option<&'static str> {
    instruction_doc(up, locale).or_else(|| directive_doc(up, locale)).or_else(|| macro_doc(up, locale))
}

pub fn hover_doc(word: &str, locale: Locale) -> Option<String> {
    let up = word.to_ascii_uppercase();
    let tr = locale == Locale::Tr;
    let (kind, desc) = if let Some(d) = instruction_doc(&up, locale) {
        (if tr { "8086 komutu" } else { "8086 Instruction" }, d)
    } else if let Some(d) = register_doc(&up, locale) {
        (if tr { "8086 yazmacı" } else { "8086 Register" }, d)
    } else if let Some(d) = directive_doc(&up, locale) {
        (if tr { "Derleyici yönergesi" } else { "Assembler Directive" }, d)
    } else {
        (if tr { "`emu8086.inc` makrosu" } else { "`emu8086.inc` Macro" }, macro_doc(&up, locale)?)
    };
    Some(format!("**`{up}`** *({kind})*\n\n{desc}"))
}

fn instruction_doc(up: &str, locale: Locale) -> Option<&'static str> {
    if !INSTRUCTIONS.contains(&up) {
        return None;
    }
    Some(match (up, locale) {
        ("MOV", Locale::En) => "Copy data from source to destination (`MOV dst, src`). Flags unaffected.",
        ("MOV", Locale::Tr) => "Kaynaktan hedefe veri kopyalar (`MOV dst, src`). Bayrakları değiştirmez.",
        ("ADD", Locale::En) => "Add source to destination (`dst = dst + src`). Updates CF, ZF, SF, OF, PF, AF.",
        ("ADD", Locale::Tr) => "Kaynağı hedefe ekler (`dst = dst + src`). CF, ZF, SF, OF, PF, AF bayraklarını günceller.",
        ("SUB", Locale::En) => "Subtract source from destination (`dst = dst - src`). Updates flags.",
        ("SUB", Locale::Tr) => "Hedeften kaynağı çıkarır (`dst = dst - src`). Bayrakları günceller.",
        ("CMP", Locale::En) => "Compare operands (`dst - src`, discards result, updates flags).",
        ("CMP", Locale::Tr) => "İki işleneni karşılaştırır (`dst - src`, sonucu atar, bayrakları günceller).",
        ("XCHG", Locale::En) => "Swap the two operands.",
        ("XCHG", Locale::Tr) => "İki işlenenin içeriğini yer değiştirir.",
        ("MUL" | "IMUL", Locale::En) => "Multiply: 8-bit `AX = AL * src`, 16-bit `DX:AX = AX * src`. `IMUL` is signed.",
        ("MUL" | "IMUL", Locale::Tr) => "Çarpma: 8 bit `AX = AL * src`, 16 bit `DX:AX = AX * src`. `IMUL` işaretlidir.",
        ("DIV" | "IDIV", Locale::En) => "Divide: 8-bit `AL = AX / src`, `AH` = remainder; 16-bit `AX = DX:AX / src`, `DX` = remainder. `IDIV` is signed.",
        ("DIV" | "IDIV", Locale::Tr) => "Bölme: 8 bit `AL = AX / src`, kalan `AH`; 16 bit `AX = DX:AX / src`, kalan `DX`. `IDIV` işaretlidir.",
        ("INC" | "DEC", Locale::En) => "Add or subtract 1. `CF` does not change.",
        ("INC" | "DEC", Locale::Tr) => "1 ekler ya da 1 çıkarır. `CF` değişmez.",
        ("ADC" | "SBB", Locale::En) => "Add or subtract together with `CF`, for numbers wider than 16 bits.",
        ("ADC" | "SBB", Locale::Tr) => "`CF` ile birlikte toplar ya da çıkarır; 16 bitten geniş sayılar içindir.",
        ("NEG", Locale::En) => "Two's complement: `dst = 0 - dst`.",
        ("NEG", Locale::Tr) => "İkiye tümleyen: `dst = 0 - dst`.",
        ("AND" | "OR" | "XOR", Locale::En) => "Bitwise operation, result in the first operand. Clears `CF` and `OF`.",
        ("AND" | "OR" | "XOR", Locale::Tr) => "Bit düzeyinde işlem, sonuç ilk işlenende. `CF` ve `OF` sıfırlanır.",
        ("NOT", Locale::En) => "Invert every bit. Flags unaffected.",
        ("NOT", Locale::Tr) => "Bütün bitleri ters çevirir. Bayrakları değiştirmez.",
        ("TEST", Locale::En) => "Like `AND`, but only the flags change.",
        ("TEST", Locale::Tr) => "`AND` gibidir ama yalnız bayraklar değişir.",
        ("SHL" | "SAL" | "SHR" | "SAR", Locale::En) => "Shift bits; the last bit out goes to `CF`. `SAR` keeps the sign.",
        ("SHL" | "SAL" | "SHR" | "SAR", Locale::Tr) => "Bitleri kaydırır; son çıkan bit `CF`'ye geçer. `SAR` işareti korur.",
        ("ROL" | "ROR" | "RCL" | "RCR", Locale::En) => "Rotate bits. `RCL`/`RCR` rotate through `CF`.",
        ("ROL" | "ROR" | "RCL" | "RCR", Locale::Tr) => "Bitleri döndürür. `RCL`/`RCR`, `CF` üzerinden döndürür.",
        ("CBW", Locale::En) => "Sign-extend `AL` into `AX`.",
        ("CBW", Locale::Tr) => "`AL`'yi işaretini koruyarak `AX`'e genişletir.",
        ("CWD", Locale::En) => "Sign-extend `AX` into `DX:AX`.",
        ("CWD", Locale::Tr) => "`AX`'i işaretini koruyarak `DX:AX`'e genişletir.",
        ("LDS" | "LES", Locale::En) => "Load a far pointer: offset into the register, segment into `DS`/`ES`.",
        ("LDS" | "LES", Locale::Tr) => "Uzak işaretçi yükler: ofset yazmaca, segment `DS`/`ES`'ye.",
        ("JCXZ", Locale::En) => "Jump if `CX` is 0. Short jump.",
        ("JCXZ", Locale::Tr) => "`CX` 0 ise atlar. Kısa atlamadır.",
        ("JE" | "JZ", Locale::En) => "Jump if equal (`ZF = 1`).",
        ("JE" | "JZ", Locale::Tr) => "Eşitse atlar (`ZF = 1`).",
        ("JNE" | "JNZ", Locale::En) => "Jump if not equal (`ZF = 0`).",
        ("JNE" | "JNZ", Locale::Tr) => "Eşit değilse atlar (`ZF = 0`).",
        ("JA" | "JNBE" | "JAE" | "JNB" | "JNC" | "JB" | "JNAE" | "JC" | "JBE" | "JNA", Locale::En) => "Conditional jump after an unsigned comparison (above / below).",
        ("JA" | "JNBE" | "JAE" | "JNB" | "JNC" | "JB" | "JNAE" | "JC" | "JBE" | "JNA", Locale::Tr) => "İşaretsiz karşılaştırmadan sonra koşullu atlama (above: büyük, below: küçük).",
        ("JG" | "JNLE" | "JGE" | "JNL" | "JL" | "JNGE" | "JLE" | "JNG", Locale::En) => "Conditional jump after a signed comparison (greater / less).",
        ("JG" | "JNLE" | "JGE" | "JNL" | "JL" | "JNGE" | "JLE" | "JNG", Locale::Tr) => "İşaretli karşılaştırmadan sonra koşullu atlama (greater: büyük, less: küçük).",
        ("JMP", Locale::En) => "Unconditional jump to target label.",
        ("JMP", Locale::Tr) => "Hedef etikete koşulsuz atlar.",
        ("CALL", Locale::En) => "Push return address onto stack and jump to procedure.",
        ("CALL", Locale::Tr) => "Dönüş adresini yığına atar ve alt programa atlar.",
        ("RET", Locale::En) => "Pop return address from stack and return from procedure.",
        ("RET", Locale::Tr) => "Yığından dönüş adresini alır ve alt programdan döner.",
        ("INT", Locale::En) => "Software interrupt (`INT imm8`). Common: `INT 21h` (DOS), `INT 10h` (Video), `INT 16h` (Keyboard).",
        ("INT", Locale::Tr) => "Yazılımsal kesme (`INT imm8`). Yaygın: `INT 21h` (DOS), `INT 10h` (Video), `INT 16h` (Klavye).",
        ("IN", Locale::En) => "Read byte/word from I/O port into `AL`/`AX` (`IN AL, port`).",
        ("IN", Locale::Tr) => "G/Ç portundan `AL`/`AX` yazmacına bayt/kelime okur (`IN AL, port`).",
        ("OUT", Locale::En) => "Write byte/word from `AL`/`AX` to I/O port (`OUT port, AL`).",
        ("OUT", Locale::Tr) => "`AL`/`AX` yazmacından G/Ç portuna bayt/kelime yazar (`OUT port, AL`).",
        ("PUSH", Locale::En) => "Decrement `SP` by 2 and store 16-bit operand on stack.",
        ("PUSH", Locale::Tr) => "`SP` değerini 2 azaltır ve 16-bit işleneni yığına yazar.",
        ("POP", Locale::En) => "Load 16-bit value from stack into operand and increment `SP` by 2.",
        ("POP", Locale::Tr) => "Yığından 16-bit değer okur ve `SP` değerini 2 artırır.",
        ("LEA", Locale::En) => "Load effective address of memory operand into register (`LEA DX, msg`).",
        ("LEA", Locale::Tr) => "Bellek işleneninin etkin adresini yazmaca yükler (`LEA DX, msg`).",
        ("LOOP", Locale::En) => "Decrement `CX` and jump if `CX != 0`.",
        ("LOOP", Locale::Tr) => "`CX` değerini 1 azaltır ve `CX != 0` ise atlar.",
        ("HLT", Locale::En) => "Halt CPU execution.",
        ("HLT", Locale::Tr) => "İşlemciyi durdurur.",
        (_, Locale::En) => "8086/8087 instruction.",
        (_, Locale::Tr) => "8086/8087 komutu.",
    })
}

fn register_doc(up: &str, locale: Locale) -> Option<&'static str> {
    if !REGISTERS.contains(&up) {
        return None;
    }
    Some(match (up, locale) {
        ("AX" | "AH" | "AL", Locale::En) => "Accumulator register (16-bit `AX`, high `AH`, low `AL`). Used for arithmetic and I/O.",
        ("AX" | "AH" | "AL", Locale::Tr) => "Akümülatör yazmacı (16-bit `AX`, üst `AH`, alt `AL`). Aritmetik ve G/Ç için kullanılır.",
        ("BX" | "BH" | "BL", Locale::En) => "Base register (`BX`, `BH`, `BL`). Can be used as a memory base pointer.",
        ("BX" | "BH" | "BL", Locale::Tr) => "Taban yazmacı (`BX`, `BH`, `BL`). Bellek taban işaretçisi olarak kullanılabilir.",
        ("CX" | "CH" | "CL", Locale::En) => "Counter register (`CX`, `CH`, `CL`). Used by `LOOP`, `REP`, and shift/rotate counts.",
        ("CX" | "CH" | "CL", Locale::Tr) => "Sayaç yazmacı (`CX`, `CH`, `CL`). `LOOP`, `REP` ve kaydırma sayıları için kullanılır.",
        ("DX" | "DH" | "DL", Locale::En) => "Data register (`DX`, `DH`, `DL`). Used in `MUL`/`DIV`, `INT 21h`, and port I/O.",
        ("DX" | "DH" | "DL", Locale::Tr) => "Veri yazmacı (`DX`, `DH`, `DL`). `MUL`/`DIV`, `INT 21h` ve port G/Ç için kullanılır.",
        ("SI" | "DI", Locale::En) => "Source/Destination Index register for string and indexed memory operations.",
        ("SI" | "DI", Locale::Tr) => "Dizgi ve indeksli bellek işlemleri için Kaynak/Hedef İndeks yazmacı.",
        ("SP" | "BP", Locale::En) => "Stack Pointer (`SP`) / Base Pointer (`BP`) addressing the `SS` segment.",
        ("SP" | "BP", Locale::Tr) => "`SS` segmentinde çalışan Yığın İşaretçisi (`SP`) / Taban İşaretçisi (`BP`).",
        ("CS" | "DS" | "ES" | "SS", Locale::En) => "16-bit Segment register (`CS` code, `DS` data, `ES` extra, `SS` stack).",
        ("CS" | "DS" | "ES" | "SS", Locale::Tr) => "16-bit Segment yazmacı (`CS` kod, `DS` veri, `ES` ek, `SS` yığın).",
        (_, Locale::En) => "8086 CPU register.",
        (_, Locale::Tr) => "8086 işlemci yazmacı.",
    })
}

fn directive_doc(up: &str, locale: Locale) -> Option<&'static str> {
    if !DIRECTIVES.contains(&up) {
        return None;
    }
    Some(match (up, locale) {
        ("ORG", Locale::En) => "Set origin offset (e.g., `ORG 100h` for `.COM` programs).",
        ("ORG", Locale::Tr) => "Başlangıç ofsetini ayarlar (ör. `.COM` programları için `ORG 100h`).",
        ("DB", Locale::En) => "Define Byte(s) (`msg DB 'Hello', 0`).",
        ("DB", Locale::Tr) => "Bayt tanımlar (`msg DB 'Merhaba', 0`).",
        ("DW", Locale::En) => "Define Word(s) (16-bit).",
        ("DW", Locale::Tr) => "Word (16-bit) tanımlar.",
        ("DD", Locale::En) => "Define Doubleword(s) (32-bit).",
        ("DD", Locale::Tr) => "Doubleword (32-bit) tanımlar.",
        ("EQU", Locale::En) => "Define compile-time constant (`MAX EQU 100`).",
        ("EQU", Locale::Tr) => "Derleme zamanı sabiti tanımlar (`MAX EQU 100`).",
        ("PROC" | "ENDP", Locale::En) => "Begin/end procedure block.",
        ("PROC" | "ENDP", Locale::Tr) => "Alt program (prosedür) bloğunu başlatır/bitirir.",
        ("MACRO" | "ENDM", Locale::En) => "Begin/end macro definition.",
        ("MACRO" | "ENDM", Locale::Tr) => "Makro tanımını başlatır/bitirir.",
        ("INCLUDE", Locale::En) => "Include external assembly file (e.g., `INCLUDE 'emu8086.inc'`).",
        ("INCLUDE", Locale::Tr) => "Harici assembly dosyasını dahil eder (ör. `INCLUDE 'emu8086.inc'`).",
        (_, Locale::En) => "8086 assembler directive.",
        (_, Locale::Tr) => "8086 derleyici yönergesi.",
    })
}

fn macro_doc(up: &str, locale: Locale) -> Option<&'static str> {
    if !MACROS.contains(&up) {
        return None;
    }
    Some(match (up, locale) {
        ("PRINT" | "PRINTN", Locale::En) => "Print string literal to screen (`PRINTN` appends newline).",
        ("PRINT" | "PRINTN", Locale::Tr) => "Metin sabitini ekrana yazdırır (`PRINTN` yeni satır ekler).",
        ("PUTC", Locale::En) => "Print single character (`PUTC 'A'`).",
        ("PUTC", Locale::Tr) => "Tek karakter yazdırır (`PUTC 'A'`).",
        ("GOTOXY", Locale::En) => "Move text cursor to `(col, row)`.",
        ("GOTOXY", Locale::Tr) => "Metin imlecini `(sütun, satır)` konumuna taşır.",
        ("SCAN_NUM", Locale::En) => "Read signed integer from keyboard into `CX` (requires `DEFINE_SCAN_NUM`).",
        ("SCAN_NUM", Locale::Tr) => "Klavyeden işaretli tamsayı okur ve `CX`'e yazar (`DEFINE_SCAN_NUM` gerektirir).",
        ("PRINT_NUM", Locale::En) => "Print signed integer in `AX` (requires `DEFINE_PRINT_NUM`).",
        ("PRINT_NUM", Locale::Tr) => "`AX` içindeki işaretli tamsayıyı yazdırır (`DEFINE_PRINT_NUM` gerektirir).",
        ("PRINT_NUM_UNS", Locale::En) => "Print unsigned integer in `AX` (requires `DEFINE_PRINT_NUM_UNS`).",
        ("PRINT_NUM_UNS", Locale::Tr) => "`AX` içindeki işaretsiz tamsayıyı yazdırır (`DEFINE_PRINT_NUM_UNS` gerektirir).",
        ("CLEAR_SCREEN", Locale::En) => "Clear screen (requires `DEFINE_CLEAR_SCREEN`).",
        ("CLEAR_SCREEN", Locale::Tr) => "Ekranı temizler (`DEFINE_CLEAR_SCREEN` gerektirir).",
        (_, Locale::En) => "`emu8086.inc` helper macro.",
        (_, Locale::Tr) => "`emu8086.inc` yardımcı makrosu.",
    })
}
