//! As much JSON as `ph ls --json` and the guard's files need.
use std::collections::HashMap;

#[derive(Debug, PartialEq, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Map(HashMap<String, Json>),
}

impl Json {
    pub fn read(s: &str) -> Option<Json> {
        let mut r = Reader { b: s.as_bytes(), i: 0 };
        let v = r.value(0)?;
        r.space();
        (r.i == r.b.len()).then_some(v)
    }
    pub fn get(&self, k: &str) -> &Json {
        if let Json::Map(m) = self { m.get(k).unwrap_or(&Json::Null) } else { &Json::Null }
    }
    pub fn str(&self) -> &str {
        if let Json::Str(s) = self { s } else { "" }
    }
    pub fn num(&self) -> Option<f64> {
        if let Json::Num(n) = self { Some(*n) } else { None }
    }
    pub fn list(&self) -> &[Json] {
        if let Json::List(l) = self { l } else { &[] }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn take(&mut self, c: u8) -> Option<()> {
        self.space();
        (self.b.get(self.i) == Some(&c)).then(|| self.i += 1)
    }
    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.b[self.i..].starts_with(w.as_bytes()).then(|| self.i += w.len())?;
        Some(v)
    }
    fn value(&mut self, deep: usize) -> Option<Json> {
        if deep > 60 {
            return None;
        }
        self.space();
        match self.b.get(self.i)? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut l = Vec::new();
                if self.take(b']').is_some() {
                    return Some(Json::List(l));
                }
                loop {
                    l.push(self.value(deep + 1)?);
                    if self.take(b',').is_none() {
                        return self.take(b']').map(|()| Json::List(l));
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut m = HashMap::new();
                if self.take(b'}').is_some() {
                    return Some(Json::Map(m));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    self.take(b':')?;
                    m.insert(k, self.value(deep + 1)?);
                    if self.take(b',').is_none() {
                        return self.take(b'}').map(|()| Json::Map(m));
                    }
                }
            }
            _ => {
                let from = self.i;
                while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[from..self.i]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }
    fn hex(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        self.take(b'"')?;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let mut n = self.hex()?;
                            if (0xD800..0xDC00).contains(&n) && self.b[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                n = 0x10000 + ((n - 0xD800) << 10) + self.hex()?.checked_sub(0xDC00)?;
                            }
                            char::from_u32(n).unwrap_or('\u{FFFD}')
                        }
                        other => other as char,
                    };
                    out.extend(ch.to_string().bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ph_writes_and_refuses_half_of_it() {
        let j = Json::read(r#" [{"pane":"p\u00e4\ud83d\ude00\n\"","tab":-1.5e1,"x":null,"l":[]}, true] "#).unwrap();
        assert_eq!(j.list()[0].get("pane").str(), "pä😀\n\"");
        assert_eq!(j.list()[0].get("tab").num(), Some(-15.0));
        assert_eq!(j.list()[0].get("missing"), &Json::Null);
        for bad in ["", "[1,", "{\"a\":1", "[1] 2", "\"\\u12", &"[".repeat(5000)] {
            assert_eq!(Json::read(bad), None);
        }
    }
}
