#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcResult {
    pub expression: String,
    pub display: String,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

/// Evaluate a mathematical expression if the input is a valid calculation.
/// Plain numbers like `"2026"` return `None` so they don't hijack file search.
pub fn evaluate(input: &str) -> Option<CalcResult> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (tokens, has_operation) = tokenize(trimmed)?;
    if tokens.is_empty() || !has_operation {
        return None;
    }

    let mut parser = Parser { tokens, pos: 0 };
    let value = parser.parse_expr()?;
    if parser.pos != parser.tokens.len() || !value.is_finite() {
        return None;
    }

    let raw = format_raw(value);
    let display = format_with_commas(&raw);

    Some(CalcResult {
        expression: trimmed.to_owned(),
        display,
        raw,
    })
}

fn tokenize(input: &str) -> Option<(Vec<Token>, bool)> {
    let mut tokens = Vec::new();
    let mut has_operation = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() || ch == ',' {
            i += 1;
            continue;
        }

        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() {
                let c = chars[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let s: String = chars[start..i].iter().collect();
            if s == "." {
                return None;
            }
            let num: f64 = s.parse().ok()?;
            tokens.push(Token::Number(num));
            continue;
        }

        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let lower = ident.to_ascii_lowercase();
            match lower.as_str() {
                "pi" | "e" | "sqrt" | "abs" | "sin" | "cos" | "tan" | "ln" | "log" | "floor"
                | "ceil" | "round" => {
                    has_operation = true;
                    tokens.push(Token::Ident(lower));
                }
                _ => return None,
            }
            continue;
        }

        match ch {
            '+' => {
                has_operation = true;
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' | '−' => {
                has_operation = true;
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' | '×' => {
                has_operation = true;
                if ch == '*' && chars.get(i + 1) == Some(&'*') {
                    tokens.push(Token::Caret);
                    i += 2;
                } else {
                    tokens.push(Token::Star);
                    i += 1;
                }
            }
            '/' | '÷' => {
                has_operation = true;
                tokens.push(Token::Slash);
                i += 1;
            }
            '%' => {
                has_operation = true;
                tokens.push(Token::Percent);
                i += 1;
            }
            '^' => {
                has_operation = true;
                tokens.push(Token::Caret);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            _ => return None,
        }
    }

    Some((tokens, has_operation))
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos)?.clone();
        self.pos += 1;
        Some(tok)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.next();
                    left += self.parse_term()?;
                }
                Token::Minus => {
                    self.next();
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.next();
                    left *= self.parse_unary()?;
                }
                Token::Slash => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    left /= rhs;
                }
                Token::Percent => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    left %= rhs;
                }
                // Implicit multiplication: `2(3+4)`, `2pi`, `(2+3)(4+5)`
                Token::LParen | Token::Ident(_) => {
                    left *= self.parse_unary()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.next();
                Some(-self.parse_unary()?)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_primary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_unary()?;
            let res = base.powf(exp);
            if res.is_finite() { Some(res) } else { None }
        } else {
            Some(base)
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Number(n) => Some(n),
            Token::Ident(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                func => {
                    if !matches!(self.next(), Some(Token::LParen)) {
                        return None;
                    }
                    let arg = self.parse_expr()?;
                    if !matches!(self.next(), Some(Token::RParen)) {
                        return None;
                    }
                    let res = match func {
                        "sqrt" => arg.sqrt(),
                        "abs" => arg.abs(),
                        "sin" => arg.sin(),
                        "cos" => arg.cos(),
                        "tan" => arg.tan(),
                        "ln" => arg.ln(),
                        "log" => arg.log10(),
                        "floor" => arg.floor(),
                        "ceil" => arg.ceil(),
                        "round" => arg.round(),
                        _ => return None,
                    };
                    if res.is_finite() { Some(res) } else { None }
                }
            },
            Token::LParen => {
                let inner = self.parse_expr()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return None;
                }
                Some(inner)
            }
            _ => None,
        }
    }
}

fn format_raw(value: f64) -> String {
    let normalized = if value.abs() < 1e-12 { 0.0 } else { value };
    // Clean floating-point noise (e.g. `0.1 + 0.2` -> `0.3`).
    let rounded = (normalized * 1e10).round() / 1e10;
    let display_val = if (normalized - rounded).abs() < 1e-12 {
        rounded
    } else {
        normalized
    };

    if display_val.fract() == 0.0 && display_val.abs() < 1e15 {
        format!("{}", display_val as i64)
    } else {
        let s = format!("{display_val:.10}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        }
    }
}

fn format_with_commas(raw: &str) -> String {
    let (neg, rest) = match raw.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, raw),
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };

    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(raw.len() + bytes.len() / 3);
    if neg {
        out.push('-');
    }
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_basic_arithmetic_and_noise() {
        assert_eq!(evaluate("100 + 100").unwrap().display, "200");
        assert_eq!(evaluate("1+1").unwrap().raw, "2");
        assert_eq!(evaluate("0.1 + 0.2").unwrap().raw, "0.3");
        assert_eq!(evaluate("1000 * 1000").unwrap().display, "1,000,000");
        assert_eq!(evaluate("1000 * 1000").unwrap().raw, "1000000");
    }

    #[test]
    fn respects_precedence_parens_power_and_funcs() {
        assert_eq!(evaluate("2 + 3 * 4").unwrap().raw, "14");
        assert_eq!(evaluate("(2 + 3) * 4").unwrap().raw, "20");
        assert_eq!(evaluate("2^10").unwrap().display, "1,024");
        assert_eq!(evaluate("2**8").unwrap().raw, "256");
        assert_eq!(evaluate("-5 + 12").unwrap().raw, "7");
        assert_eq!(evaluate("sqrt(81)").unwrap().raw, "9");
        assert_eq!(evaluate("2(3+4)").unwrap().raw, "14");
    }

    #[test]
    fn ignores_non_expressions_and_div_by_zero() {
        assert!(evaluate("2026").is_none());
        assert!(evaluate("terminal").is_none());
        assert!(evaluate("10 / 0").is_none());
        assert!(evaluate("1 + ").is_none());
        assert!(evaluate("").is_none());
    }
}
