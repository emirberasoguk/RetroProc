//! What each instruction does to the flags, with a short description for those `knowledge.rs`
//! only names. Flags follow the Intel 8086 Family User's Manual.

use crate::knowledge::Locale;

const ARITH: &str = "CF OF SF ZF AF PF";
const SHIFT: &str = "CF OF SF ZF PF|AF";
const NONE: &str = "";

/// (mnemonics, flags as `changed|undefined`, English, Turkish)
type Info = (&'static [&'static str], &'static str, &'static str, &'static str);

const INFO: &[Info] = &[
    (&["MOV"], NONE, "", ""),
    (&["XCHG"], NONE, "Exchanges two operands (`XCHG AX, BX`).", "İki işleneni yer değiştirir (`XCHG AX, BX`)."),
    (&["LEA", "PUSH", "POP", "CALL", "RET", "JMP", "LOOP", "IN", "OUT", "HLT"], NONE, "", ""),
    (&["LDS"], NONE, "Loads a far pointer: offset into the register, segment into `DS`.", "Uzak işaretçi yükler: ofset yazmaca, segment `DS`'ye."),
    (&["LES"], NONE, "Loads a far pointer: offset into the register, segment into `ES`.", "Uzak işaretçi yükler: ofset yazmaca, segment `ES`'ye."),
    (&["PUSHA"], NONE, "Pushes all general registers (80186+).", "Bütün genel yazmaçları yığına atar (80186+)."),
    (&["POPA"], NONE, "Pops all general registers (80186+).", "Bütün genel yazmaçları yığından alır (80186+)."),
    (&["PUSHF"], NONE, "Pushes the flags register.", "Bayrak yazmacını yığına atar."),
    (&["POPF"], "CF PF AF ZF SF TF IF DF OF", "Pops the flags register.", "Bayrak yazmacını yığından alır."),
    (&["ADD", "SUB", "CMP"], ARITH, "", ""),
    (&["ADC"], ARITH, "Adds source and carry (`dst = dst + src + CF`).", "Kaynağı ve eldeyi ekler (`dst = dst + src + CF`)."),
    (&["SBB"], ARITH, "Subtracts source and borrow (`dst = dst - src - CF`).", "Kaynağı ve ödüncü çıkarır (`dst = dst - src - CF`)."),
    (&["NEG"], ARITH, "Two's complement negation (`dst = 0 - dst`). `CF` is 0 only when the operand was 0.", "İkiye tümleyen alır (`dst = 0 - dst`). `CF` yalnız işlenen 0 iken 0 olur."),
    (&["INC"], "OF SF ZF AF PF", "Adds 1. `CF` does not change.", "1 artırır. `CF` değişmez."),
    (&["DEC"], "OF SF ZF AF PF", "Subtracts 1. `CF` does not change.", "1 azaltır. `CF` değişmez."),
    (&["MUL"], "CF OF|SF ZF AF PF", "Unsigned multiply: byte `AX = AL * src`, word `DX:AX = AX * src`.", "İşaretsiz çarpma: bayt `AX = AL * src`, word `DX:AX = AX * src`."),
    (&["IMUL"], "CF OF|SF ZF AF PF", "Signed multiply: byte `AX = AL * src`, word `DX:AX = AX * src`.", "İşaretli çarpma: bayt `AX = AL * src`, word `DX:AX = AX * src`."),
    (&["DIV"], "|CF OF SF ZF AF PF", "Unsigned divide: byte `AL = AX / src`, `AH` = remainder; word `AX = DX:AX / src`, `DX` = remainder. Overflow raises INT 0.", "İşaretsiz bölme: bayt `AL = AX / src`, `AH` = kalan; word `AX = DX:AX / src`, `DX` = kalan. Taşma INT 0 üretir."),
    (&["IDIV"], "|CF OF SF ZF AF PF", "Signed divide: byte `AL = AX / src`, `AH` = remainder; word `AX = DX:AX / src`, `DX` = remainder. Overflow raises INT 0.", "İşaretli bölme: bayt `AL = AX / src`, `AH` = kalan; word `AX = DX:AX / src`, `DX` = kalan. Taşma INT 0 üretir."),
    (&["CBW"], NONE, "Sign-extends `AL` into `AX`.", "`AL` değerini işaretini koruyarak `AX`'e genişletir."),
    (&["CWD"], NONE, "Sign-extends `AX` into `DX:AX`.", "`AX` değerini işaretini koruyarak `DX:AX`'e genişletir."),
    (&["DAA"], "CF AF SF ZF PF|OF", "Decimal adjust `AL` after adding packed BCD.", "Paketli BCD toplamadan sonra `AL`'yi düzeltir."),
    (&["DAS"], "CF AF SF ZF PF|OF", "Decimal adjust `AL` after subtracting packed BCD.", "Paketli BCD çıkarmadan sonra `AL`'yi düzeltir."),
    (&["AAA"], "CF AF|OF SF ZF PF", "ASCII adjust `AL` after addition.", "Toplamadan sonra `AL`'yi ASCII basamağına düzeltir."),
    (&["AAS"], "CF AF|OF SF ZF PF", "ASCII adjust `AL` after subtraction.", "Çıkarmadan sonra `AL`'yi ASCII basamağına düzeltir."),
    (&["AAM"], "SF ZF PF|CF OF AF", "Splits `AL` into decimal digits (`AH = AL / 10`, `AL = AL mod 10`).", "`AL`'yi onluk basamaklara ayırır (`AH = AL / 10`, `AL = AL mod 10`)."),
    (&["AAD"], "SF ZF PF|CF OF AF", "Joins two decimal digits before `DIV` (`AL = AH * 10 + AL`, `AH = 0`).", "`DIV` öncesi iki basamağı birleştirir (`AL = AH * 10 + AL`, `AH = 0`)."),
    (&["AND"], "CF=0 OF=0 SF ZF PF|AF", "Bitwise AND.", "Bit düzeyinde VE."),
    (&["OR"], "CF=0 OF=0 SF ZF PF|AF", "Bitwise OR.", "Bit düzeyinde VEYA."),
    (&["XOR"], "CF=0 OF=0 SF ZF PF|AF", "Bitwise XOR. `XOR AX, AX` clears the register.", "Bit düzeyinde özel VEYA. `XOR AX, AX` yazmacı sıfırlar."),
    (&["TEST"], "CF=0 OF=0 SF ZF PF|AF", "ANDs the operands and keeps only the flags.", "İşlenenleri VE'ler, yalnız bayrakları tutar."),
    (&["NOT"], NONE, "Inverts every bit.", "Bütün bitleri tersler."),
    (&["SHL", "SAL"], SHIFT, "Shifts left; the last bit out goes to `CF`.", "Sola kaydırır; çıkan son bit `CF`'ye gider."),
    (&["SHR"], SHIFT, "Shifts right and fills with 0; the last bit out goes to `CF`.", "Sağa kaydırır, 0 ile doldurur; çıkan son bit `CF`'ye gider."),
    (&["SAR"], SHIFT, "Shifts right and keeps the sign bit; the last bit out goes to `CF`.", "Sağa kaydırır, işaret bitini korur; çıkan son bit `CF`'ye gider."),
    (&["ROL"], "CF OF", "Rotates left.", "Sola döndürür."),
    (&["ROR"], "CF OF", "Rotates right.", "Sağa döndürür."),
    (&["RCL"], "CF OF", "Rotates left through `CF`.", "`CF` üzerinden sola döndürür."),
    (&["RCR"], "CF OF", "Rotates right through `CF`.", "`CF` üzerinden sağa döndürür."),
    (&["JZ", "JE"], NONE, "Jumps if equal / zero (`ZF = 1`).", "Eşitse / sıfırsa atlar (`ZF = 1`)."),
    (&["JNZ", "JNE"], NONE, "Jumps if not equal / not zero (`ZF = 0`).", "Eşit değilse / sıfır değilse atlar (`ZF = 0`)."),
    (&["JC", "JB", "JNAE"], NONE, "Jumps if below, unsigned (`CF = 1`).", "İşaretsiz küçükse atlar (`CF = 1`)."),
    (&["JNC", "JAE", "JNB"], NONE, "Jumps if above or equal, unsigned (`CF = 0`).", "İşaretsiz büyük veya eşitse atlar (`CF = 0`)."),
    (&["JA", "JNBE"], NONE, "Jumps if above, unsigned (`CF = 0` and `ZF = 0`).", "İşaretsiz büyükse atlar (`CF = 0` ve `ZF = 0`)."),
    (&["JBE", "JNA"], NONE, "Jumps if below or equal, unsigned (`CF = 1` or `ZF = 1`).", "İşaretsiz küçük veya eşitse atlar (`CF = 1` veya `ZF = 1`)."),
    (&["JL", "JNGE"], NONE, "Jumps if less, signed (`SF != OF`).", "İşaretli küçükse atlar (`SF != OF`)."),
    (&["JGE", "JNL"], NONE, "Jumps if greater or equal, signed (`SF = OF`).", "İşaretli büyük veya eşitse atlar (`SF = OF`)."),
    (&["JG", "JNLE"], NONE, "Jumps if greater, signed (`ZF = 0` and `SF = OF`).", "İşaretli büyükse atlar (`ZF = 0` ve `SF = OF`)."),
    (&["JLE", "JNG"], NONE, "Jumps if less or equal, signed (`ZF = 1` or `SF != OF`).", "İşaretli küçük veya eşitse atlar (`ZF = 1` veya `SF != OF`)."),
    (&["JS"], NONE, "Jumps if negative (`SF = 1`).", "Negatifse atlar (`SF = 1`)."),
    (&["JNS"], NONE, "Jumps if not negative (`SF = 0`).", "Negatif değilse atlar (`SF = 0`)."),
    (&["JO"], NONE, "Jumps on signed overflow (`OF = 1`).", "İşaretli taşma varsa atlar (`OF = 1`)."),
    (&["JNO"], NONE, "Jumps if there was no signed overflow (`OF = 0`).", "İşaretli taşma yoksa atlar (`OF = 0`)."),
    (&["JP", "JPE"], NONE, "Jumps on even parity (`PF = 1`).", "Eşlik çiftse atlar (`PF = 1`)."),
    (&["JNP", "JPO"], NONE, "Jumps on odd parity (`PF = 0`).", "Eşlik tekse atlar (`PF = 0`)."),
    (&["JCXZ"], NONE, "Jumps if `CX = 0`.", "`CX = 0` ise atlar."),
    (&["LOOPE", "LOOPZ"], NONE, "Decrements `CX`, jumps while `CX != 0` and `ZF = 1`.", "`CX`'i azaltır, `CX != 0` ve `ZF = 1` iken atlar."),
    (&["LOOPNE", "LOOPNZ"], NONE, "Decrements `CX`, jumps while `CX != 0` and `ZF = 0`.", "`CX`'i azaltır, `CX != 0` ve `ZF = 0` iken atlar."),
    (&["RETF"], NONE, "Returns from a far procedure: pops `IP`, then `CS`.", "Uzak alt programdan döner: `IP`, sonra `CS` alınır."),
    (&["INT"], "IF=0 TF=0", "", ""),
    (&["INTO"], "IF=0 TF=0", "Calls INT 4 if `OF = 1`. The flags change only then.", "`OF = 1` ise INT 4 çağırır. Bayraklar yalnız o zaman değişir."),
    (&["IRET"], "CF PF AF ZF SF TF IF DF OF", "Returns from an interrupt: pops `IP`, `CS` and the flags.", "Kesmeden döner: `IP`, `CS` ve bayraklar yığından alınır."),
    (&["NOP"], NONE, "Does nothing for one instruction.", "Bir komutluk süre boyunca hiçbir şey yapmaz."),
    (&["WAIT", "FWAIT"], NONE, "Waits for the 8087.", "8087'yi bekler."),
    (&["LOCK"], NONE, "Locks the bus for the next instruction.", "Sonraki komut için veri yolunu kilitler."),
    (&["CLC"], "CF=0", "Clears the carry flag.", "Elde bayrağını sıfırlar."),
    (&["STC"], "CF=1", "Sets the carry flag.", "Elde bayrağını 1 yapar."),
    (&["CMC"], "CF", "Inverts the carry flag.", "Elde bayrağını tersler."),
    (&["CLD"], "DF=0", "String instructions move forward.", "Dizgi komutları ileri doğru çalışır."),
    (&["STD"], "DF=1", "String instructions move backward.", "Dizgi komutları geri doğru çalışır."),
    (&["CLI"], "IF=0", "Disables maskable interrupts.", "Maskelenebilir kesmeleri kapatır."),
    (&["STI"], "IF=1", "Enables maskable interrupts.", "Maskelenebilir kesmeleri açar."),
    (&["LAHF"], NONE, "Copies the low flags byte into `AH`.", "Alt bayrak baytını `AH`'ye kopyalar."),
    (&["SAHF"], "SF ZF AF PF CF", "Copies `AH` into the low flags byte.", "`AH`'yi alt bayrak baytına kopyalar."),
    (&["XLAT"], NONE, "Table lookup: `AL = DS:[BX + AL]`.", "Tablodan okur: `AL = DS:[BX + AL]`."),
    (&["REP"], NONE, "Repeats the string instruction `CX` times.", "Dizgi komutunu `CX` kez yineler."),
    (&["REPE", "REPZ"], NONE, "Repeats while `CX != 0` and `ZF = 1`.", "`CX != 0` ve `ZF = 1` iken yineler."),
    (&["REPNE", "REPNZ"], NONE, "Repeats while `CX != 0` and `ZF = 0`.", "`CX != 0` ve `ZF = 0` iken yineler."),
    (&["MOVSB", "MOVSW"], NONE, "Copies `DS:[SI]` to `ES:[DI]`, then moves `SI` and `DI`.", "`DS:[SI]`'yi `ES:[DI]`'ye kopyalar, `SI` ve `DI`'yi ilerletir."),
    (&["STOSB", "STOSW"], NONE, "Stores `AL`/`AX` at `ES:[DI]`, then moves `DI`.", "`AL`/`AX`'i `ES:[DI]`'ye yazar, `DI`'yi ilerletir."),
    (&["LODSB", "LODSW"], NONE, "Loads `AL`/`AX` from `DS:[SI]`, then moves `SI`.", "`DS:[SI]`'den `AL`/`AX`'e okur, `SI`'yi ilerletir."),
    (&["SCASB", "SCASW"], ARITH, "Compares `AL`/`AX` with `ES:[DI]`, then moves `DI`.", "`AL`/`AX`'i `ES:[DI]` ile karşılaştırır, `DI`'yi ilerletir."),
    (&["CMPSB", "CMPSW"], ARITH, "Compares `DS:[SI]` with `ES:[DI]`, then moves both.", "`DS:[SI]` ile `ES:[DI]`'yi karşılaştırır, ikisini de ilerletir."),
];

/// Description (may be empty when `knowledge.rs` has one) and a line about the flags.
pub fn lookup(word: &str, locale: Locale) -> Option<(&'static str, String)> {
    let up = word.to_ascii_uppercase();
    let (_, flags, en, tr) = INFO.iter().find(|i| i.0.contains(&up.as_str()))?;
    let tr_locale = locale == Locale::Tr;
    let (changed, undefined) = flags.split_once('|').unwrap_or((flags, ""));
    let mut line = format!("**{}:** ", if tr_locale { "Bayraklar" } else { "Flags" });
    match (changed, tr_locale) {
        ("", _) if !undefined.is_empty() => {}
        ("", false) => line.push_str("not changed"),
        ("", true) => line.push_str("değişmez"),
        _ => line.push_str(&format!("`{changed}`")),
    }
    if !undefined.is_empty() {
        if !changed.is_empty() {
            line.push_str("; ");
        }
        line.push_str(&format!("{} `{undefined}`", if tr_locale { "tanımsız" } else { "undefined" }));
    }
    Some((if tr_locale { tr } else { en }, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_of_common_instructions() {
        let flags = |w| lookup(w, Locale::En).unwrap().1;
        assert_eq!(flags("inc"), "**Flags:** `OF SF ZF AF PF`");
        assert_eq!(flags("MOV"), "**Flags:** not changed");
        assert_eq!(flags("div"), "**Flags:** undefined `CF OF SF ZF AF PF`");
        assert_eq!(lookup("and", Locale::Tr).unwrap().1, "**Bayraklar:** `CF=0 OF=0 SF ZF PF`; tanımsız `AF`");
    }

    #[test]
    fn every_8086_instruction_is_listed_once() {
        for i in crate::knowledge::INSTRUCTIONS.iter().filter(|i| !i.starts_with('F') || **i == "FWAIT") {
            assert_eq!(INFO.iter().filter(|e| e.0.contains(i)).count(), 1, "{i}");
        }
    }
}
