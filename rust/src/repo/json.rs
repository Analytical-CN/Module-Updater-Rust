//! 极简 JSON 解析（仓库索引/清单/Release API 共用，零外部依赖）。

#[derive(Debug, Clone)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}
impl J {
    pub(super) fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(x, _)| x == k).map(|(_, y)| y),
            _ => None,
        }
    }
    pub(super) fn as_str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => "",
        }
    }
    pub(super) fn as_arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => &[],
        }
    }
    pub(super) fn as_i64(&self) -> i64 {
        match self {
            J::Num(n) => *n as i64,
            J::Str(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
    pub(super) fn as_bool(&self) -> bool {
        matches!(self, J::Bool(true))
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn val(&mut self, depth: usize) -> Result<J, String> {
        if depth > 48 {
            return Err("json too deep".into());
        }
        self.ws();
        let c = *self.s.get(self.i).ok_or("eof")?;
        match c {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? == b'}' {
                        self.i += 1;
                        break;
                    }
                    let k = self.str()?;
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? != b':' {
                        return Err("colon".into());
                    }
                    self.i += 1;
                    let x = self.val(depth + 1)?;
                    v.push((k, x));
                    self.ws();
                    match *self.s.get(self.i).ok_or("eof")? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("obj".into()),
                    }
                }
                Ok(J::Obj(v))
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? == b']' {
                        self.i += 1;
                        break;
                    }
                    v.push(self.val(depth + 1)?);
                    self.ws();
                    match *self.s.get(self.i).ok_or("eof")? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("arr".into()),
                    }
                }
                Ok(J::Arr(v))
            }
            b'"' => Ok(J::Str(self.str()?)),
            b't' => {
                if self.s.get(self.i..self.i + 4) == Some(b"true") {
                    self.i += 4;
                    Ok(J::Bool(true))
                } else {
                    Err("lit".into())
                }
            }
            b'f' => {
                if self.s.get(self.i..self.i + 5) == Some(b"false") {
                    self.i += 5;
                    Ok(J::Bool(false))
                } else {
                    Err("lit".into())
                }
            }
            b'n' => {
                if self.s.get(self.i..self.i + 4) == Some(b"null") {
                    self.i += 4;
                    Ok(J::Null)
                } else {
                    Err("lit".into())
                }
            }
            _ => {
                let st = self.i;
                while self.i < self.s.len() {
                    let ch = self.s[self.i];
                    if ch.is_ascii_digit()
                        || ch == b'-'
                        || ch == b'+'
                        || ch == b'.'
                        || ch == b'e'
                        || ch == b'E'
                    {
                        self.i += 1;
                    } else {
                        break;
                    }
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).map_err(|_| "num")?;
                let n: f64 = t.parse().map_err(|_| "num")?;
                Ok(J::Num(n))
            }
        }
    }
    fn str(&mut self) -> Result<String, String> {
        if *self.s.get(self.i).ok_or("eof")? != b'"' {
            return Err("str".into());
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c == b'"' {
                self.i += 1;
                return Ok(out);
            }
            if c == b'\\' {
                self.i += 1;
                let e = *self.s.get(self.i).ok_or("eof")?;
                self.i += 1;
                match e {
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4).ok_or("eof")?)
                            .map_err(|_| "hex")?;
                        let v = u32::from_str_radix(h, 16).map_err(|_| "hex")?;
                        self.i += 4;
                        out.push(char::from_u32(v).unwrap_or(' '));
                    }
                    x => out.push(x as char),
                }
            } else {
                let rest = std::str::from_utf8(&self.s[self.i..]).map_err(|_| "utf8")?;
                let ch = rest.chars().next().ok_or("eof")?;
                out.push(ch);
                self.i += ch.len_utf8();
            }
        }
        Err("unterminated".into())
    }
}

pub(super) fn parse_json(s: &str) -> Result<J, String> {
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
    };
    let v = p.val(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err("trailing".into());
    }
    Ok(v)
}

