use std::collections::HashMap;

use crate::types::VarFormatHint;

use super::lexer::{Token, TokenKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Var,
    Label,
    Proc,
    Equ,
    Segment,
}

impl SymbolKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SymbolKind::Var => "var",
            SymbolKind::Label => "label",
            SymbolKind::Proc => "proc",
            SymbolKind::Equ => "equ",
            SymbolKind::Segment => "segment",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExprSymbolInfo {
    pub name: String,
    pub kind: SymbolKind,
    pub offset: u16,
    pub segment_name: String,
    pub segment_para: u16,
    pub size: u8,
    pub elements: usize,
    pub value: Option<i64>,
    pub line: usize,
    pub format_hint: VarFormatHint,
}

pub struct ExprContext<'a> {
    pub current_offset: u16,
    pub current_segment_name: &'a str,
    pub current_segment_para: u16,
    pub symbols: &'a HashMap<String, ExprSymbolInfo>,
}

impl<'a> ExprContext<'a> {
    #[inline]
    pub fn lookup_symbol(&self, upper_name: &str) -> Option<&ExprSymbolInfo> {
        self.symbols.get(upper_name)
    }
}

#[derive(Debug, Clone)]
pub struct ExprResult {
    pub resolved: bool,
    pub value: i64,
    pub is_relocatable_seg: bool,
    pub reloc_segment_name: Option<String>,
    pub referenced_symbol: Option<ExprSymbolInfo>,
    pub is_memory_ref_candidate: bool,
}

struct Parser<'a> {
    tokens: &'a [Token],
    ctx: &'a ExprContext<'a>,
    pos: usize,
    depth: usize,
    unresolved: bool,
    reloc_seg_name: Option<String>,
    ref_sym: Option<ExprSymbolInfo>,
    sym_count: usize,
    has_explicit_offset: bool,
    has_arithmetic_with_const: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn consume(&mut self) -> &'a Token {
        let tok = &self.tokens[self.pos];
        self.pos += 1;
        tok
    }

    fn parse_or(&mut self) -> i64 {
        let mut left = self.parse_xor();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Pipe || (t.kind == TokenKind::Ident && t.upper == "OR") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_xor();
                left |= right;
            } else {
                break;
            }
        }
        left
    }

    fn parse_xor(&mut self) -> i64 {
        let mut left = self.parse_and();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Caret || (t.kind == TokenKind::Ident && t.upper == "XOR") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_and();
                left ^= right;
            } else {
                break;
            }
        }
        left
    }

    fn parse_and(&mut self) -> i64 {
        let mut left = self.parse_add_sub();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Amp || (t.kind == TokenKind::Ident && t.upper == "AND") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_add_sub();
                left &= right;
            } else {
                break;
            }
        }
        left
    }

    fn parse_add_sub(&mut self) -> i64 {
        let mut left = self.parse_shift();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Plus {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_shift();
                left = left.wrapping_add(right);
            } else if t.kind == TokenKind::Minus {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_shift();
                left = left.wrapping_sub(right);
            } else if t.kind == TokenKind::LBracket {
                if self.depth > 128 {
                    self.unresolved = true;
                    return 0;
                }
                self.consume();
                self.has_arithmetic_with_const = true;
                self.depth += 1;
                let right = self.parse_or();
                self.depth -= 1;
                if self.peek().is_some_and(|tok| tok.kind == TokenKind::RBracket) {
                    self.consume();
                } else {
                    self.unresolved = true;
                }
                left = left.wrapping_add(right);
            } else {
                break;
            }
        }
        left
    }

    fn parse_shift(&mut self) -> i64 {
        let mut left = self.parse_mul_div();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Shl || (t.kind == TokenKind::Ident && t.upper == "SHL") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_mul_div();
                left = left.wrapping_shl((right as u64 & 63) as u32);
            } else if t.kind == TokenKind::Shr || (t.kind == TokenKind::Ident && t.upper == "SHR") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_mul_div();
                left = (left as u64).wrapping_shr((right as u64 & 63) as u32) as i64;
            } else {
                break;
            }
        }
        left
    }

    fn parse_mul_div(&mut self) -> i64 {
        let mut left = self.parse_unary();
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Star {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_unary();
                left = left.wrapping_mul(right);
            } else if t.kind == TokenKind::Slash {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_unary();
                left = if right == 0 { 0 } else { left.wrapping_div(right) };
            } else if t.kind == TokenKind::Percent || (t.kind == TokenKind::Ident && t.upper == "MOD") {
                self.consume();
                self.has_arithmetic_with_const = true;
                let right = self.parse_unary();
                left = if right == 0 { 0 } else { left.wrapping_rem(right) };
            } else {
                break;
            }
        }
        left
    }

    fn parse_unary(&mut self) -> i64 {
        if self.depth > 128 {
            self.unresolved = true;
            return 0;
        }
        let Some(t) = self.peek() else {
            self.unresolved = true;
            return 0;
        };
        if t.kind == TokenKind::Plus {
            self.consume();
            self.depth += 1;
            let v = self.parse_unary();
            self.depth -= 1;
            return v;
        }
        if t.kind == TokenKind::Minus {
            self.consume();
            self.depth += 1;
            let v = self.parse_unary().wrapping_neg();
            self.depth -= 1;
            return v;
        }
        if t.kind == TokenKind::Tilde || (t.kind == TokenKind::Ident && t.upper == "NOT") {
            self.consume();
            self.depth += 1;
            let v = self.parse_unary();
            self.depth -= 1;
            return !v;
        }
        if t.kind == TokenKind::Ident && t.upper == "OFFSET" {
            self.consume();
            self.has_explicit_offset = true;
            self.depth += 1;
            let v = self.parse_add_sub();
            self.depth -= 1;
            return v;
        }
        if t.kind == TokenKind::Ident && t.upper == "SEG" {
            self.consume();
            self.has_explicit_offset = true;
            if let Some(next) = self.peek() {
                if next.kind == TokenKind::Ident {
                    let next_upper = next.upper.clone();
                    self.consume();
                    if let Some(sym) = self.ctx.lookup_symbol(&next_upper) {
                        self.reloc_seg_name = Some(if sym.kind == SymbolKind::Segment {
                            sym.name.clone()
                        } else {
                            sym.segment_name.clone()
                        });
                        return sym.segment_para as i64;
                    }
                    self.unresolved = true;
                    return 0;
                }
            }
            self.unresolved = true;
            return 0;
        }
        let next_is_unary_arg = self.tokens.get(self.pos + 1).is_some_and(|n| {
            !matches!(
                n.kind,
                TokenKind::Plus
                    | TokenKind::Minus
                    | TokenKind::Star
                    | TokenKind::Slash
                    | TokenKind::Percent
                    | TokenKind::Amp
                    | TokenKind::Pipe
                    | TokenKind::Caret
                    | TokenKind::Shl
                    | TokenKind::Shr
                    | TokenKind::RParen
                    | TokenKind::Comma
                    | TokenKind::RBracket
                    | TokenKind::Eq
            )
        });
        if t.kind == TokenKind::Ident
            && t.upper == "LOW"
            && next_is_unary_arg
            && self.ctx.lookup_symbol("LOW").is_none()
        {
            self.consume();
            return self.parse_unary() & 0xff;
        }
        if t.kind == TokenKind::Ident
            && t.upper == "HIGH"
            && next_is_unary_arg
            && self.ctx.lookup_symbol("HIGH").is_none()
        {
            self.consume();
            return (self.parse_unary() >> 8) & 0xff;
        }
        if t.kind == TokenKind::Ident
            && (t.upper == "TYPE" || t.upper == "SIZE" || t.upper == "LENGTH")
            && self
                .tokens
                .get(self.pos + 1)
                .is_some_and(|n| n.kind == TokenKind::Ident)
            && self.ctx.lookup_symbol(&t.upper).is_none()
        {
            let op = t.upper.clone();
            self.consume();
            self.has_explicit_offset = true;
            if let Some(next) = self.peek() {
                if next.kind == TokenKind::Ident {
                    let next_upper = next.upper.clone();
                    self.consume();
                    if let Some(sym) = self.ctx.lookup_symbol(&next_upper) {
                        if op == "TYPE" {
                            return sym.size as i64;
                        }
                        if op == "LENGTH" {
                            return sym.elements as i64;
                        }
                        return (sym.size as usize * sym.elements) as i64;
                    }
                    self.unresolved = true;
                    return 0;
                }
            }
            self.unresolved = true;
            return 0;
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> i64 {
        let Some(t) = self.peek() else {
            self.unresolved = true;
            return 0;
        };

        if t.kind == TokenKind::Number {
            let val = t.num_value.unwrap_or(0);
            self.consume();
            return val;
        }

        if t.kind == TokenKind::String {
            let text = t.text.clone();
            self.consume();
            let codes: Vec<i64> = text.chars().map(|c| (c as u32 & 0xff) as i64).collect();
            if codes.is_empty() {
                return 0;
            }
            if codes.len() == 1 {
                return codes[0];
            }
            if codes.len() == 2 {
                return (codes[0] << 8) | codes[1];
            }
            let mut acc: i64 = 0;
            for &c in codes.iter().take(4) {
                acc = (acc << 8) | c;
            }
            return acc;
        }

        if t.kind == TokenKind::Dollar {
            self.consume();
            return self.ctx.current_offset as i64;
        }

        if t.kind == TokenKind::LParen {
            if self.depth > 128 {
                self.unresolved = true;
                return 0;
            }
            self.consume();
            self.depth += 1;
            let v = self.parse_or();
            self.depth -= 1;
            if self.peek().is_some_and(|tok| tok.kind == TokenKind::RParen) {
                self.consume();
            } else {
                self.unresolved = true;
            }
            return v;
        }

        if t.kind == TokenKind::LBracket {
            if self.depth > 128 {
                self.unresolved = true;
                return 0;
            }
            self.consume();
            self.depth += 1;
            let v = self.parse_or();
            self.depth -= 1;
            if self.peek().is_some_and(|tok| tok.kind == TokenKind::RBracket) {
                self.consume();
            } else {
                self.unresolved = true;
            }
            return v;
        }

        if t.kind == TokenKind::Ident {
            let ident_upper = t.upper.clone();
            self.consume();
            // Handle `SEGNAME:SYM` if present
            if self.peek().is_some_and(|tok| tok.kind == TokenKind::Colon)
                && self
                    .tokens
                    .get(self.pos + 1)
                    .is_some_and(|tok| tok.kind == TokenKind::Ident)
            {
                self.consume();
                let next_upper = self.consume().upper.clone();
                if let Some(sym) = self.ctx.lookup_symbol(&next_upper) {
                    self.ref_sym = Some(sym.clone());
                    self.sym_count += 1;
                    if sym.kind == SymbolKind::Segment {
                        self.reloc_seg_name = Some(sym.name.clone());
                        return sym.segment_para as i64;
                    }
                    return if sym.kind == SymbolKind::Equ {
                        sym.value.unwrap_or(0)
                    } else {
                        sym.offset as i64
                    };
                }
                self.unresolved = true;
                return 0;
            }

            if ident_upper == "@DATA" {
                if let Some(sym) = self.ctx.lookup_symbol("DATA") {
                    if sym.kind == SymbolKind::Segment {
                        self.reloc_seg_name = Some("DATA".to_string());
                        return sym.segment_para as i64;
                    }
                }
                return self.ctx.current_segment_para as i64;
            }
            if ident_upper == "@CODE" {
                if let Some(sym) = self.ctx.lookup_symbol("CODE") {
                    if sym.kind == SymbolKind::Segment {
                        self.reloc_seg_name = Some("CODE".to_string());
                        return sym.segment_para as i64;
                    }
                }
                return self.ctx.current_segment_para as i64;
            }

            if let Some(sym) = self.ctx.lookup_symbol(&ident_upper) {
                self.ref_sym = Some(sym.clone());
                self.sym_count += 1;
                if sym.kind == SymbolKind::Segment {
                    self.reloc_seg_name = Some(sym.name.clone());
                    return sym.segment_para as i64;
                }
                if sym.kind == SymbolKind::Equ {
                    return sym.value.unwrap_or(0);
                }
                return sym.offset as i64;
            }
            self.unresolved = true;
            return 0;
        }

        self.unresolved = true;
        self.consume();
        0
    }
}

pub fn evaluate_expression(tokens: &[Token], ctx: &ExprContext) -> ExprResult {
    if tokens.is_empty() {
        return ExprResult {
            resolved: false,
            value: 0,
            is_relocatable_seg: false,
            reloc_segment_name: None,
            referenced_symbol: None,
            is_memory_ref_candidate: false,
        };
    }

    let mut parser = Parser {
        tokens,
        ctx,
        pos: 0,
        depth: 0,
        unresolved: false,
        reloc_seg_name: None,
        ref_sym: None,
        sym_count: 0,
        has_explicit_offset: false,
        has_arithmetic_with_const: false,
    };

    let value = parser.parse_or();
    if parser.pos < tokens.len() {
        parser.unresolved = true;
    }

    let is_memory_ref_candidate = !parser.has_explicit_offset
        && parser.sym_count == 1
        && parser
            .ref_sym
            .as_ref()
            .is_some_and(|s| s.kind == SymbolKind::Var);

    let _ = parser.has_arithmetic_with_const;

    ExprResult {
        resolved: !parser.unresolved,
        value,
        is_relocatable_seg: parser.reloc_seg_name.is_some(),
        reloc_segment_name: parser.reloc_seg_name,
        referenced_symbol: parser.ref_sym,
        is_memory_ref_candidate,
    }
}
