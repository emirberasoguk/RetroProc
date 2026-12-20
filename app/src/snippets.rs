//! Ready-made pieces of 8086 code, in the snippet syntax of the language server protocol:
//! `${1:text}` is the first place to fill in, `$0` the place where the cursor ends up.

pub struct Snippet {
    /// Word that turns into the snippet.
    pub prefix: &'static str,
    /// English title; also the translation key.
    pub title: &'static str,
    pub body: &'static str,
    /// A whole program, not a piece of one.
    pub program: bool,
}

const fn program(prefix: &'static str, title: &'static str, body: &'static str) -> Snippet {
    Snippet { prefix, title, body, program: true }
}

const fn piece(prefix: &'static str, title: &'static str, body: &'static str) -> Snippet {
    Snippet { prefix, title, body, program: false }
}

pub const SNIPPETS: &[Snippet] = &[
    program(
        "com",
        "COM program skeleton",
        "\
org 100h

    mov     ah, 9
    lea     dx, msg
    int     21h
    $0
    ret

msg db '${1:Hello, World!}', 13, 10, '\\$'
",
    ),
    program(
        "exe",
        "EXE program skeleton (data, stack, code segments)",
        "\
data segment
msg db '${1:Hello, World!}', 13, 10, '\\$'
ends

stack segment
    dw 128 dup(0)
ends

code segment
start:
    mov     ax, data
    mov     ds, ax
    mov     es, ax

    mov     ah, 9
    lea     dx, msg
    int     21h
    $0
    mov     ax, 4C00h
    int     21h
ends

end start
",
    ),
    program(
        "emu",
        "Program with emu8086.inc (read and print numbers)",
        "\
include 'emu8086.inc'
org 100h

    print   '${1:Number: }'
    call    scan_num
    printn
    mov     ax, cx
    $0
    call    print_num
    ret

define_scan_num
define_print_num
define_print_num_uns
end
",
    ),
    program(
        "led",
        "Device: LED display",
        "\
#start=led_display.exe#
org 100h

    mov     ax, ${1:1234}
    out     199, ax
    $0
    ret
",
    ),
    program(
        "traffic",
        "Device: traffic lights",
        "\
#start=traffic_lights.exe#
org 100h

    mov     ax, ${1:0000001100001100b}
    out     4, ax
    $0
    ret
",
    ),
    program(
        "stepper",
        "Device: stepper motor",
        "\
#start=stepper_motor.exe#
org 100h

    mov     cx, ${1:8}
    mov     bl, 1
next:
    in      al, 7
    test    al, 10000000b
    jz      next
    mov     al, bl
    out     7, al
    shl     bl, 1
    cmp     bl, 8
    jb      step_done
    mov     bl, 1
step_done:
    loop    next
    $0
    ret
",
    ),
    program(
        "thermo",
        "Device: thermometer and heater",
        "\
#start=thermometer.exe#
org 100h

check:
    in      al, 125
    cmp     al, ${1:60}
    jl      too_cold
    mov     al, 0
    out     127, al
    jmp     check
too_cold:
    mov     al, 1
    out     127, al
    jmp     check
",
    ),
    program(
        "robot",
        "Device: robot",
        "\
#start=robot.exe#
org 100h

wait_robot:
    in      al, 11
    test    al, 00000010b
    jnz     wait_robot
    mov     al, ${1:1}
    out     9, al
    $0
    ret
",
    ),
    program(
        "printer",
        "Device: printer",
        "\
#start=printer.exe#
org 100h

    mov     si, 0
next:
    mov     al, text[si]
    cmp     al, 0
    je      done
    out     130, al
wait_printer:
    in      al, 130
    or      al, 0
    jnz     wait_printer
    inc     si
    jmp     next
done:
    $0
    ret

text db '${1:Hello}', 13, 10, 0
",
    ),
    piece(
        "print9",
        "Print a text with INT 21h",
        "\
\x20   mov     ah, 9
    lea     dx, ${1:msg}
    int     21h
$0",
    ),
    piece(
        "putch",
        "Print one character with INT 21h",
        "\
\x20   mov     ah, 2
    mov     dl, '${1:A}'
    int     21h
$0",
    ),
    piece(
        "getch",
        "Read one key with INT 21h",
        "\
\x20   mov     ah, 1
    int     21h
$0",
    ),
    piece(
        "newline",
        "Print a new line with INT 21h",
        "\
\x20   mov     ah, 2
    mov     dl, 13
    int     21h
    mov     dl, 10
    int     21h
$0",
    ),
    piece(
        "proc",
        "Procedure that saves its registers",
        "\
${1:name} proc
    push    ax
    $0
    pop     ax
    ret
endp
",
    ),
    piece(
        "forcx",
        "Loop with CX",
        "\
\x20   mov     cx, ${1:10}
${2:again}:
    $0
    loop    again
",
    ),
    piece(
        "forcx2",
        "Nested loop (CX saved on the stack)",
        "\
\x20   mov     cx, ${1:3}
outer:
    push    cx
    mov     cx, ${2:4}
inner:
    $0
    loop    inner
    pop     cx
    loop    outer
",
    ),
    piece(
        "printnum",
        "Print AX as a decimal number",
        "\
\x20   mov     bx, 10
    mov     cx, 0
next_digit:
    mov     dx, 0
    div     bx
    push    dx
    inc     cx
    cmp     ax, 0
    jne     next_digit
print_digit:
    pop     dx
    add     dl, '0'
    mov     ah, 2
    int     21h
    loop    print_digit
$0",
    ),
    piece(
        "macro",
        "Macro with a parameter",
        "\
${1:name} macro ${2:param}
    $0
endm
",
    ),
];

/// Text of a snippet and the byte ranges to visit in it, the final cursor place last.
pub fn expand(body: &str) -> (String, Vec<(usize, usize)>) {
    let mut text = String::with_capacity(body.len());
    let mut stops: Vec<(usize, (usize, usize))> = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find(['$', '\\']) {
        text.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        if rest.as_bytes()[i] == b'\\' {
            let n = tail.chars().next().map_or(0, char::len_utf8);
            text.push_str(&tail[..n]);
            rest = &tail[n..];
        } else if let Some((n, inner)) = tail
            .strip_prefix('{')
            .and_then(|t| t.split_once('}'))
            .and_then(|(p, _)| p.split_once(':'))
            .and_then(|(n, inner)| Some((n.parse().ok()?, inner)))
        {
            let start = text.len();
            text.push_str(inner);
            stops.push((n, (start, text.len())));
            rest = &tail[tail.find('}').unwrap() + 1..];
        } else if let Some(n) = tail.chars().next().and_then(|c| c.to_digit(10)) {
            stops.push((n as usize, (text.len(), text.len())));
            rest = &tail[1..];
        } else {
            text.push('$');
            rest = tail;
        }
    }
    text.push_str(rest);
    stops.sort_by_key(|&(n, _)| if n == 0 { usize::MAX } else { n });
    (text, stops.into_iter().map(|(_, r)| r).collect())
}

/// Snippets whose word starts with `typed`.
pub fn matching(typed: &str) -> impl Iterator<Item = &'static Snippet> + '_ {
    SNIPPETS.iter().filter(move |s| {
        !typed.is_empty() && s.prefix.get(..typed.len()).is_some_and(|p| p.eq_ignore_ascii_case(typed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    #[test]
    fn expands_stops_in_order() {
        let (text, stops) = expand("a ${2:two} '\\$' ${1:one}$0.$");
        assert_eq!(text, "a two '$' one.$");
        assert_eq!(stops, [(10, 13), (2, 5), (13, 13)]);
    }

    #[test]
    fn every_snippet_assembles_without_warnings() {
        for s in SNIPPETS {
            let (text, stops) = expand(s.body);
            assert!(!text.contains("${"), "{}", s.prefix);
            assert!(!stops.is_empty(), "{}", s.prefix);
            let src = match s.prefix {
                _ if s.program => text.clone(),
                "proc" => format!("org 100h\ncall name\nret\n{text}"),
                "macro" => format!("{text}org 100h\nname 1\nret"),
                _ => format!("org 100h\nmov ax, 5\n{text}ret\nmsg db 'a$'"),
            };
            let asm = assemble(&src);
            assert!(asm.ok, "{}: {:?}", s.prefix, asm.errors);
            assert_eq!(crate::lint::lint(&src, &asm), [], "{}", s.prefix);
            // The line waiting for input holds only the indent.
            let tidy = text.replace("    \n", "\n");
            assert_eq!(crate::format::format(&text, 4), tidy, "{} is not formatted", s.prefix);
        }
    }

    #[test]
    fn words_are_unique_and_never_code() {
        for (i, s) in SNIPPETS.iter().enumerate() {
            assert!(SNIPPETS[..i].iter().all(|o| o.prefix != s.prefix), "{}", s.prefix);
            // Tab after these words must not eat an instruction someone is typing.
            assert!(
                !crate::knowledge::is_instruction(s.prefix) && !crate::knowledge::is_macro(s.prefix),
                "{}",
                s.prefix
            );
            assert!(crate::i18n::tr_asm::TABLE.iter().any(|(en, _)| *en == s.title), "{}", s.title);
        }
        assert_eq!(matching("FORC").map(|s| s.prefix).collect::<Vec<_>>(), ["forcx", "forcx2"]);
        assert_eq!(matching("").count(), 0);
    }
}
