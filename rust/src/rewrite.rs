//! Rewrites two constructs of JavaScript that are very slow in Windows' own engine.
//!
//! `for (const [a, b] of list)` and `const [a, b] = pair` go through the iterator protocol there, which takes a hundred times as long
//! as reading the elements by index. Scenes use both for every single cell. The result behaves the same: `__list` and `__row`
//! (js/shim.js) hand arrays through and fall back to a real iterator for everything else.

/// Position after the token at `i`: strings, templates, comments and regular expressions count as one token, so do words.
/// `before` is the end of the text in front of it without spaces, needed to tell a division from a regular expression.
fn token(s: &[u8], i: usize, before: &[u8]) -> usize {
    let find = |from: usize, end: &[u8]| s[from..].windows(end.len()).position(|w| w == end).map_or(s.len(), |p| from + p + end.len());
    match s[i] {
        b'/' if s.get(i + 1) == Some(&b'/') => s[i..].iter().position(|c| *c == b'\n').map_or(s.len(), |p| i + p),
        b'/' if s.get(i + 1) == Some(&b'*') => find(i + 2, b"*/"),
        q @ (b'"' | b'\'') => {
            let mut j = i + 1;
            while j < s.len() && s[j] != q {
                j += if s[j] == b'\\' { 2 } else { 1 };
            }
            (j + 1).min(s.len())
        }
        b'`' => {
            let mut j = i + 1;
            while j < s.len() && s[j] != b'`' {
                if s[j] == b'\\' {
                    j += 2;
                } else if s[j] == b'$' && s.get(j + 1) == Some(&b'{') {
                    j = until(s, j + 2, b"").map_or(s.len(), |e| e + 1);
                } else {
                    j += 1;
                }
            }
            (j + 1).min(s.len())
        }
        b'/' if regex_may_start(before) => {
            let (mut j, mut class) = (i + 1, false);
            while j < s.len() && (class || s[j] != b'/') && s[j] != b'\n' {
                match s[j] {
                    b'\\' => j += 1,
                    b'[' => class = true,
                    b']' => class = false,
                    _ => {}
                }
                j += 1;
            }
            (j + 1).min(s.len())
        }
        c if word(c) => i + s[i..].iter().take_while(|c| word(**c)).count(),
        _ => i + 1,
    }
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

fn regex_may_start(before: &[u8]) -> bool {
    let Some(last) = before.last() else { return true };
    if word(*last) {
        let n = before.iter().rev().take_while(|c| word(**c)).count();
        return matches!(&before[before.len() - n..], b"return" | b"typeof" | b"case" | b"in" | b"of" | b"delete" | b"void" | b"else");
    }
    !matches!(last, b')' | b']' | b'}')
}

/// Position of the bracket that closes the text starting at `i`, or of one of the bytes in `stop` outside of all brackets.
fn until(s: &[u8], mut i: usize, stop: &[u8]) -> Option<usize> {
    let (mut depth, mut last) = (0, i);
    while i < s.len() {
        match s[i] {
            c if depth == 0 && stop.contains(&c) => return Some(i),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return Some(i),
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        let next = token(s, i, &s[..last]);
        if !s[i].is_ascii_whitespace() {
            last = next;
        }
        i = next;
    }
    None
}

/// End of the statement at `i`. Nothing if that is not certain.
fn statement(s: &[u8], i: usize) -> Option<usize> {
    let i = spaces(s, i);
    let head = |i: usize| {
        let i = spaces(s, i);
        if s.get(i) == Some(&b'(') { until(s, i + 1, b"").map(|e| e + 1) } else { None }
    };
    let end = token(s, i.min(s.len().checked_sub(1)?), b"");
    match s.get(i..end)? {
        b"{" => until(s, i + 1, b"").map(|e| e + 1),
        b"for" | b"while" => statement(s, head(end)?),
        b"if" => {
            let then = statement(s, head(end)?)?;
            let next = spaces(s, then);
            if s[next..].starts_with(b"else") && !s.get(next + 4).is_some_and(|c| word(*c)) { statement(s, next + 4) } else { Some(then) }
        }
        b"do" | b"try" | b"switch" | b"with" | b"function" | b"class" => None,
        _ if s[i] == b'/' => None,
        _ => match until(s, i, b";\n")? {
            e if s[e] == b';' => Some(e + 1),
            e if s[e] == b'}' => Some(e),
            _ => None,
        },
    }
}

fn spaces(s: &[u8], i: usize) -> usize {
    i + s[i..].iter().take_while(|c| c.is_ascii_whitespace()).count()
}

fn name(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(word) && !t.as_bytes()[0].is_ascii_digit()
}

/// The names in `[a, , b]` at `i` with their places, and the position after it. Nothing for defaults, rests and nested patterns.
fn pattern(src: &str, i: usize) -> Option<(Vec<(usize, &str)>, usize)> {
    let end = i + src[i..].find(']')?;
    let names: Vec<_> = src[i + 1..end].split(',').map(str::trim).enumerate().filter(|(_, n)| !n.is_empty()).collect();
    names.iter().all(|(_, n)| name(n)).then_some((names, end + 1))
}

struct Rewriter {
    n: usize,
}

impl Rewriter {
    fn text(&mut self, src: &str) -> String {
        let s = src.as_bytes();
        let mut out = String::with_capacity(s.len() + s.len() / 16);
        let (mut i, mut copied, mut last) = (0, 0, 0);
        while i < s.len() {
            let end = token(s, i, &s[..last]);
            // Not a property like `x.for`
            let own = last == 0 || s[last - 1] != b'.';
            let new = match &s[i..end] {
                b"for" if own => self.each(src, end),
                b"const" | b"let" if own => self.unpack(src, i, end),
                _ => None,
            };
            if let Some((text, to)) = new {
                out.push_str(&src[copied..i]);
                out.push_str(&text);
                (i, copied, last) = (to, to, to);
                continue;
            }
            if !s[i].is_ascii_whitespace() && !(s[i] == b'/' && matches!(s.get(i + 1), Some(b'/' | b'*'))) {
                last = end;
            }
            i = end;
        }
        out.push_str(&src[copied..]);
        out
    }

    /// `for (const x of list)`, starting behind `for`
    fn each(&mut self, src: &str, i: usize) -> Option<(String, usize)> {
        let s = src.as_bytes();
        let i = spaces(s, i);
        if s.get(i) != Some(&b'(') {
            return None;
        }
        let i = spaces(s, i + 1);
        let w = token(s, i.min(s.len() - 1), b"(");
        let kind = &src[i..w];
        if !matches!(kind, "const" | "let") {
            return None;
        }
        let i = spaces(s, w);
        let (names, end) = if s.get(i) == Some(&b'[') {
            pattern(src, i)?
        } else {
            let end = token(s, i, b"");
            name(&src[i..end]).then_some((vec![(usize::MAX, &src[i..end])], end))?
        };
        let i = spaces(s, end);
        if !src[i..].starts_with("of") || word(*s.get(i + 2)?) {
            return None;
        }
        let close = until(s, i + 2, b"")?;
        if s[close] != b')' {
            return None;
        }
        let body = spaces(s, close + 1);
        let end = statement(s, body)?;
        self.n += 1;
        let n = self.n;
        let list = self.text(src[i + 2..close].trim());
        let body = self.text(&src[body..end]);
        let mut take = String::new();
        if names[..] == [(usize::MAX, names.first().map_or("", |n| n.1))] {
            take += &format!("{kind} {} = __a{n}[__i{n}];", names[0].1);
        } else {
            take += &format!("{kind} __e{n} = __row(__a{n}[__i{n}])");
            names.iter().for_each(|(k, x)| take += &format!(", {x} = __e{n}[{k}]"));
            take += ";";
        }
        // The plain form of a loop: with assignments in its condition, the engine compiles some loops anew for every element
        Some((format!("for (let __i{n} = 0, __a{n} = __list({list}); __i{n} < __a{n}.length; __i{n}++) {{ {take} {body} }}"), end))
    }

    /// `const [a, b] = pair` with the word at `i..end`
    fn unpack(&mut self, src: &str, i: usize, end: usize) -> Option<(String, usize)> {
        let s = src.as_bytes();
        let at = spaces(s, end);
        if s.get(at) != Some(&b'[') {
            return None;
        }
        let (names, p) = pattern(src, at)?;
        let p = spaces(s, p);
        if s.get(p) != Some(&b'=') || names.is_empty() {
            return None;
        }
        // Without a semicolon at the end it is not clear what still belongs to it
        let stop = until(s, p + 1, b",;\n").filter(|e| matches!(s[*e], b',' | b';'))?;
        self.n += 1;
        let n = self.n;
        let from = self.text(src[p + 1..stop].trim());
        let mut out = format!("{} __e{n} = __row({from})", &src[i..end]);
        for (k, x) in &names {
            out += &format!(", {x} = __e{n}[{k}]");
        }
        Some((out, stop))
    }
}

pub fn rewrite(src: &str) -> String {
    Rewriter { n: 0 }.text(src)
}

#[cfg(test)]
mod tests {
    use super::rewrite;

    #[test]
    fn loops_and_pairs() {
        assert_eq!(
            rewrite("for (const [a, , b] of f(x)) g(a); h()"),
            "for (let __i1 = 0, __a1 = __list(f(x)); __i1 < __a1.length; __i1++) { const __e1 = __row(__a1[__i1]), a = __e1[0], b = __e1[2]; g(a); } h()"
        );
        assert_eq!(
            rewrite("for(let c of s){if(c)continue;y+=c}"),
            "for (let __i1 = 0, __a1 = __list(s); __i1 < __a1.length; __i1++) { let c = __a1[__i1]; {if(c)continue;y+=c} }"
        );
        assert_eq!(
            rewrite("{ for (const a of b) if (a) { c(); } else for (;;) d(a) }"),
            "{ for (let __i1 = 0, __a1 = __list(b); __i1 < __a1.length; __i1++) { const a = __a1[__i1]; if (a) { c(); } else for (;;) d(a)  }}"
        );
        assert_eq!(rewrite("const [x, y] = p[0], z = 1;"), "const __e1 = __row(p[0]), x = __e1[0], y = __e1[1], z = 1;");
    }

    #[test]
    fn leaves_the_rest_alone() {
        for t in [
            "for (let i = 0; i < 3; i++) {}",
            "for (const k in o) {}",
            "for (const { a, b } of list) {}",
            "for (const [a = 1] of list) {}",
            "const [a, ...rest] = list;",
            "const { a, b } = o;",
            "x = \"for (const a of b)\"; // for (const a of b)\n/* const [a] = b; */ y = `for (const a of ${b})`;",
            "s.split(/for (const a of \"/)",
            "a.for (b); [a, b] = [b, a];",
            "const [a, b] = c\nd()",
            "for (const a of b) c(a)\nd()",
        ] {
            assert_eq!(rewrite(t), t);
        }
    }

    #[test]
    fn finds_the_end() {
        assert_eq!(rewrite("const [a] = s.split(/[;,)]/);b"), "const __e1 = __row(s.split(/[;,)]/)), a = __e1[0];b");
        assert!(rewrite("const q = a / 2; for (const [m] of [[1]]) f(m / 2);").contains("__list([[1]])"));
        assert!(rewrite("for (const a of b.map((x) => { for (const [c] of x) d(c); return x; })) e(a);").contains("__a2"));
    }
}
