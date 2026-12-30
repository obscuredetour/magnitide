//! Just enough Lua to read what KOReader writes down: a file that is
//! `return` and one table, of strings, numbers, booleans and more tables,
//! as its settings and the files beside each book are. Nothing is run; a
//! file that is anything else isn't read.

/// A value in such a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Nil,
    Bool(bool),
    Number(f64),
    Str(String),
    /// Each entry with its key, in the file's order.
    Table(Vec<(Key, Value)>),
}

/// What a table's entry goes by: its name, or its place in a list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    Name(String),
    Index(i64),
}

impl Value {
    /// The entry called `name`, of a table that has one.
    pub(crate) fn get(&self, name: &str) -> Option<&Value> {
        let Value::Table(entries) = self else { return None };
        entries.iter().find(|(key, _)| matches!(key, Key::Name(n) if n == name)).map(|(_, value)| value)
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// What a table holds, in the file's order (nothing, for anything else).
    pub(crate) fn items(&self) -> impl Iterator<Item = &Value> {
        let entries = match self {
            Value::Table(entries) => entries.as_slice(),
            _ => &[],
        };
        entries.iter().map(|(_, value)| value)
    }
}

/// Tables inside tables, at most: KOReader's own go a handful deep.
const DEEPEST: usize = 64;

/// The table a file returns; `None` for anything this doesn't understand.
pub(crate) fn parse(text: &[u8]) -> Option<Value> {
    let mut p = Parser { rest: text };
    p.space();
    if p.word() != Some("return") {
        return None;
    }
    let value = p.value(0)?;
    p.space();
    p.rest.is_empty().then_some(value)
}

struct Parser<'a> {
    rest: &'a [u8],
}

impl<'a> Parser<'a> {
    /// Past white space and comments (`-- to the end of the line`).
    fn space(&mut self) {
        loop {
            match self.rest {
                [b' ' | b'\t' | b'\r' | b'\n', rest @ ..] => self.rest = rest,
                [b'-', b'-', ..] => {
                    let end = self.rest.iter().position(|&b| b == b'\n').unwrap_or(self.rest.len());
                    self.rest = &self.rest[end..];
                }
                _ => return,
            }
        }
    }

    /// Past `byte`, if it's next (after any space).
    fn take(&mut self, byte: u8) -> bool {
        self.space();
        match self.rest.split_first() {
            Some((&first, rest)) if first == byte => {
                self.rest = rest;
                true
            }
            _ => false,
        }
    }

    /// A bare word (`return`, `true`, a name), if one is next.
    fn word(&mut self) -> Option<&'a str> {
        let len = self.rest.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
        if len == 0 || self.rest[0].is_ascii_digit() {
            return None;
        }
        let (word, rest) = self.rest.split_at(len);
        self.rest = rest;
        std::str::from_utf8(word).ok()
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        self.space();
        match *self.rest.first()? {
            b'{' => self.table(depth),
            quote @ (b'"' | b'\'') => self.string(quote).map(Value::Str),
            b'-' | b'.' | b'0'..=b'9' => self.number().map(Value::Number),
            _ => match self.word()? {
                "true" => Some(Value::Bool(true)),
                "false" => Some(Value::Bool(false)),
                "nil" => Some(Value::Nil),
                // What Lua writes for a number that isn't one.
                "nan" => Some(Value::Number(f64::NAN)),
                "inf" => Some(Value::Number(f64::INFINITY)),
                _ => None,
            },
        }
    }

    fn table(&mut self, depth: usize) -> Option<Value> {
        if depth >= DEEPEST || !self.take(b'{') {
            return None;
        }
        let mut entries = Vec::new();
        let mut place = 0;
        loop {
            if self.take(b'}') {
                return Some(Value::Table(entries));
            }
            let key = if self.take(b'[') {
                // ["name"] = or [3] =
                let key = match self.value(depth + 1)? {
                    Value::Str(name) => Key::Name(name),
                    Value::Number(n) if n.fract() == 0.0 => Key::Index(n as i64),
                    _ => return None,
                };
                if !(self.take(b']') && self.take(b'=')) {
                    return None;
                }
                key
            } else {
                // name = value, or a value in its place in a list.
                let before = self.rest;
                match self.word() {
                    Some(name) if self.take(b'=') => Key::Name(name.to_owned()),
                    _ => {
                        self.rest = before;
                        place += 1;
                        Key::Index(place)
                    }
                }
            };
            entries.push((key, self.value(depth + 1)?));
            if !(self.take(b',') || self.take(b';')) {
                return self.take(b'}').then_some(Value::Table(entries));
            }
        }
    }

    fn number(&mut self) -> Option<f64> {
        let len =
            self.rest.iter().take_while(|b| b.is_ascii_alphanumeric() || matches!(**b, b'-' | b'+' | b'.')).count();
        let (text, rest) = self.rest.split_at(len);
        let text = std::str::from_utf8(text).ok()?;
        let number = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            Some(hex) => i64::from_str_radix(hex, 16).ok()? as f64,
            None => text.parse().ok()?,
        };
        self.rest = rest;
        Some(number)
    }

    /// A string in `quote`s, its escapes undone. Lua's strings are bytes;
    /// what isn't UTF-8 among them is replaced.
    fn string(&mut self, quote: u8) -> Option<String> {
        let mut bytes = Vec::new();
        let mut at = 1;
        loop {
            match *self.rest.get(at)? {
                b if b == quote => break,
                b'\\' => {
                    at += 1;
                    match *self.rest.get(at)? {
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'a' => bytes.push(7),
                        b'b' => bytes.push(8),
                        b'f' => bytes.push(12),
                        b'v' => bytes.push(11),
                        // A line's end after a backslash is a new line in the string.
                        b'\r' if self.rest.get(at + 1) == Some(&b'\n') => {
                            at += 1;
                            bytes.push(b'\n');
                        }
                        b'\r' | b'\n' => bytes.push(b'\n'),
                        b'x' => {
                            let hex = std::str::from_utf8(self.rest.get(at + 1..at + 3)?).ok()?;
                            bytes.push(u8::from_str_radix(hex, 16).ok()?);
                            at += 2;
                        }
                        // \z skips the white space after it.
                        b'z' => {
                            while self.rest.get(at + 1).is_some_and(u8::is_ascii_whitespace) {
                                at += 1;
                            }
                        }
                        // A byte by its number, in up to three digits.
                        b'0'..=b'9' => {
                            let mut byte = 0u32;
                            let mut digits = 0;
                            while digits < 3 && self.rest.get(at).is_some_and(u8::is_ascii_digit) {
                                byte = byte * 10 + u32::from(self.rest[at] - b'0');
                                at += 1;
                                digits += 1;
                            }
                            at -= 1;
                            bytes.push(u8::try_from(byte).ok()?);
                        }
                        other => bytes.push(other),
                    }
                }
                // A string doesn't run over a line's end.
                b'\n' => return None,
                b => bytes.push(b),
            }
            at += 1;
        }
        self.rest = &self.rest[at + 1..];
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(n: &str) -> Key {
        Key::Name(n.into())
    }

    fn text(s: &str) -> Value {
        Value::Str(s.into())
    }

    #[test]
    fn a_table_as_koreader_writes_one() {
        let file = "-- we can read Lua syntax here!\nreturn {\n    [\"doc_pages\"] = 612,\n    [\"percent_finished\"] = 0.4712,\n    [\"summary\"] = {\n        [\"modified\"] = \"2026-12-20\",\n        [\"status\"] = \"complete\",\n    },\n    [\"highlights\"] = {\n        [1] = \"one\",\n        [2] = \"two\",\n    },\n    [\"shown\"] = true,\n}\n";
        let table = parse(file.as_bytes()).unwrap();
        assert_eq!(table.get("doc_pages"), Some(&Value::Number(612.0)));
        assert_eq!(table.get("percent_finished"), Some(&Value::Number(0.4712)));
        assert_eq!(table.get("shown"), Some(&Value::Bool(true)));
        assert_eq!(table.get("summary").and_then(|s| s.get("status")).and_then(Value::as_str), Some("complete"));
        assert_eq!(
            table.get("highlights"),
            Some(&Value::Table(vec![(Key::Index(1), text("one")), (Key::Index(2), text("two"))]))
        );
        assert_eq!(table.get("nothing"), None);
    }

    #[test]
    fn strings_have_their_escapes_undone() {
        // As Lua's %q writes them: a quote, a backslash, a new line as a
        // backslash at the line's end, and bytes by number.
        let file =
            "return { [\"note\"] = \"she said \\\"no\\\\yes\\\"\\\nnext line\\9tab \\226\\128\\148 dash\\0end\" }";
        let table = parse(file.as_bytes()).unwrap();
        assert_eq!(table.get("note"), Some(&text("she said \"no\\yes\"\nnext line\ttab \u{2014} dash\0end")));
    }

    #[test]
    fn the_other_ways_lua_writes_a_table() {
        let table = parse(b"return { name = 'x', 10, -2.5, nil, { }, [3] = false; last = 0x1F }").unwrap();
        assert_eq!(
            table,
            Value::Table(vec![
                (name("name"), text("x")),
                (Key::Index(1), Value::Number(10.0)),
                (Key::Index(2), Value::Number(-2.5)),
                (Key::Index(3), Value::Nil),
                (Key::Index(4), Value::Table(vec![])),
                (Key::Index(3), Value::Bool(false)),
                (name("last"), Value::Number(31.0)),
            ])
        );
    }

    #[test]
    fn anything_else_isnt_read() {
        for file in [
            "",
            "print('hello')",
            "return",
            "return {",
            "return { [\"a\"] = }",
            "return { [\"a\"] = \"unclosed }",
            "return { a = os.time() }",
            "return {} os.exit()",
        ] {
            assert_eq!(parse(file.as_bytes()), None, "{file}");
        }
        // Too deep to be KOReader's.
        let deep = format!("return {}{}", "{".repeat(200), "}".repeat(200));
        assert_eq!(parse(deep.as_bytes()), None);
    }
}
