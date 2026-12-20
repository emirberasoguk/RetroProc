#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    Number,
    String,
    Comma,
    Colon,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Shl,
    Shr,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Eq,
    Dot,
    Question,
    Dollar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
    pub upper: String,
    pub num_value: Option<i64>,
    pub column: usize,
}

#[inline]
pub fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || matches!(ch, '_' | '@' | '?')
}

#[inline]
pub fn is_ident_cont(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '@' | '$' | '?')
}

pub fn strip_comments(line: &str) -> &str {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                if i + 1 < len && bytes[i + 1] == q {
                    i += 2;
                    continue;
                } else {
                    quote = None;
                }
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if b == b';' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

pub fn parse_number_literal(raw: &str, default_radix: u8) -> Option<i64> {
    if raw.is_empty() {
        return None;
    }
    let s = raw.replace('_', "").to_ascii_uppercase();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();

    if let Some(body) = s.strip_prefix("0X") {
        if !body.is_empty() && body.bytes().all(|b| b.is_ascii_hexdigit()) {
            return u64::from_str_radix(body, 16).ok().map(|v| v as i64);
        }
        return None;
    }

    if s.starts_with("0B")
        && !s.ends_with('H')
        && s.len() > 2
        && s[2..].bytes().all(|b| b == b'0' || b == b'1')
        && default_radix != 16
    {
        return u64::from_str_radix(&s[2..], 2).ok().map(|v| v as i64);
    }

    let last = *bytes.last()?;
    if last == b'H' && s.len() > 1 {
        let body = &s[..s.len() - 1];
        if !body.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return u64::from_str_radix(body, 16).ok().map(|v| v as i64);
    }
    if last == b'B' && s.len() > 1 && default_radix != 16 {
        let body = &s[..s.len() - 1];
        if body.bytes().all(|b| b == b'0' || b == b'1') {
            return u64::from_str_radix(body, 2).ok().map(|v| v as i64);
        }
    }
    if (last == b'O' || last == b'Q') && s.len() > 1 {
        let body = &s[..s.len() - 1];
        if body.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
            return u64::from_str_radix(body, 8).ok().map(|v| v as i64);
        }
    }
    if last == b'D' && s.len() > 1 && default_radix != 16 {
        let body = &s[..s.len() - 1];
        if body.bytes().all(|b| b.is_ascii_digit()) {
            return u64::from_str_radix(body, 10).ok().map(|v| v as i64);
        }
    }

    if default_radix == 16
        && bytes[0].is_ascii_digit()
        && bytes.iter().all(|b| b.is_ascii_hexdigit())
    {
        return u64::from_str_radix(&s, 16).ok().map(|v| v as i64);
    }
    if default_radix == 8 && bytes.iter().all(|b| (b'0'..=b'7').contains(b)) {
        return u64::from_str_radix(&s, 8).ok().map(|v| v as i64);
    }
    if default_radix == 2 && bytes.iter().all(|b| *b == b'0' || *b == b'1') {
        return u64::from_str_radix(&s, 2).ok().map(|v| v as i64);
    }
    if bytes.iter().all(|b| b.is_ascii_digit()) {
        return u64::from_str_radix(&s, 10).ok().map(|v| v as i64);
    }
    None
}

pub fn tokenize(input: &str, default_radix: u8) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        if ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n' {
            i += 1;
            continue;
        }

        if ch == ';' {
            break;
        }

        let col = i + 1;

        if ch == '\'' || ch == '"' {
            let quote = ch;
            let mut val = String::new();
            i += 1;
            while i < len {
                if chars[i] == quote {
                    if i + 1 < len && chars[i + 1] == quote {
                        val.push(quote);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                val.push(chars[i]);
                i += 1;
            }
            tokens.push(Token {
                kind: TokenKind::String,
                upper: val.clone(),
                text: val,
                num_value: None,
                column: col,
            });
            continue;
        }

        if ch == '<' && i + 1 < len && chars[i + 1] == '<' {
            tokens.push(Token {
                kind: TokenKind::Shl,
                text: "<<".to_string(),
                upper: "<<".to_string(),
                num_value: None,
                column: col,
            });
            i += 2;
            continue;
        }
        if ch == '>' && i + 1 < len && chars[i + 1] == '>' {
            tokens.push(Token {
                kind: TokenKind::Shr,
                text: ">>".to_string(),
                upper: ">>".to_string(),
                num_value: None,
                column: col,
            });
            i += 2;
            continue;
        }

        let single_kind = match ch {
            ',' => Some(TokenKind::Comma),
            ':' => Some(TokenKind::Colon),
            '[' => Some(TokenKind::LBracket),
            ']' => Some(TokenKind::RBracket),
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '+' => Some(TokenKind::Plus),
            '-' => Some(TokenKind::Minus),
            '*' => Some(TokenKind::Star),
            '/' => Some(TokenKind::Slash),
            '%' => Some(TokenKind::Percent),
            '&' => Some(TokenKind::Amp),
            '|' => Some(TokenKind::Pipe),
            '^' => Some(TokenKind::Caret),
            '~' => Some(TokenKind::Tilde),
            '=' => Some(TokenKind::Eq),
            '.' => Some(TokenKind::Dot),
            _ => None,
        };

        if let Some(kind) = single_kind {
            let s = ch.to_string();
            tokens.push(Token {
                kind,
                upper: s.clone(),
                text: s,
                num_value: None,
                column: col,
            });
            i += 1;
            continue;
        }

        if ch == '?' && (i + 1 >= len || !is_ident_cont(chars[i + 1])) {
            tokens.push(Token {
                kind: TokenKind::Question,
                text: "?".to_string(),
                upper: "?".to_string(),
                num_value: None,
                column: col,
            });
            i += 1;
            continue;
        }

        if ch == '$' {
            // emu8086 supports $3 meaning $+3, or plain $ for current location counter
            let mut j = i + 1;
            if j < len && chars[j].is_ascii_digit() {
                while j < len && chars[j].is_ascii_digit() {
                    j += 1;
                }
                let num_str: String = chars[i + 1..j].iter().collect();
                let num = num_str.parse::<i64>().unwrap_or(0);
                tokens.push(Token {
                    kind: TokenKind::Dollar,
                    text: "$".to_string(),
                    upper: "$".to_string(),
                    num_value: None,
                    column: col,
                });
                tokens.push(Token {
                    kind: TokenKind::Plus,
                    text: "+".to_string(),
                    upper: "+".to_string(),
                    num_value: None,
                    column: col + 1,
                });
                tokens.push(Token {
                    kind: TokenKind::Number,
                    upper: num_str.clone(),
                    text: num_str,
                    num_value: Some(num),
                    column: col + 1,
                });
                i = j;
                continue;
            }
            tokens.push(Token {
                kind: TokenKind::Dollar,
                text: "$".to_string(),
                upper: "$".to_string(),
                num_value: None,
                column: col,
            });
            i += 1;
            continue;
        }

        if ch.is_ascii_digit() {
            let mut j = i + 1;
            while j < len && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let raw: String = chars[i..j].iter().collect();
            let upper = raw.to_ascii_uppercase();
            if let Some(parsed) = parse_number_literal(&raw, default_radix) {
                tokens.push(Token {
                    kind: TokenKind::Number,
                    text: raw,
                    upper,
                    num_value: Some(parsed),
                    column: col,
                });
            } else {
                tokens.push(Token {
                    kind: TokenKind::Ident,
                    text: raw,
                    upper,
                    num_value: None,
                    column: col,
                });
            }
            i = j;
            continue;
        }

        if is_ident_start(ch) {
            let mut j = i + 1;
            while j < len && is_ident_cont(chars[j]) {
                j += 1;
            }
            let raw: String = chars[i..j].iter().collect();
            let upper = raw.to_ascii_uppercase();
            tokens.push(Token {
                kind: TokenKind::Ident,
                text: raw,
                upper,
                num_value: None,
                column: col,
            });
            i = j;
            continue;
        }

        // Unknown char: skip gracefully
        i += 1;
    }

    tokens
}

pub fn split_top_level_commas(tokens: &[Token]) -> Vec<Vec<Token>> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<Vec<Token>> = Vec::new();
    let mut cur: Vec<Token> = Vec::new();
    let mut depth: usize = 0;

    for tok in tokens {
        if tok.kind == TokenKind::LParen || tok.kind == TokenKind::LBracket {
            depth += 1;
        } else if (tok.kind == TokenKind::RParen || tok.kind == TokenKind::RBracket) && depth > 0 {
            depth -= 1;
        }

        if tok.kind == TokenKind::Comma && depth == 0 {
            parts.push(cur);
            cur = Vec::new();
        } else {
            cur.push(tok.clone());
        }
    }
    parts.push(cur);
    parts
}
