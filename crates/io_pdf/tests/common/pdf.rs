//! Минимальный разбор PDF для теста K7 (S0-24): таблица xref, объекты, потоки без сжатия,
//! операторы текста в потоке содержимого, ToUnicode (bfchar) и массив ширин `W`.
//! Достаточно для файлов `rdk-io-pdf`; ошибки формата — паника теста с пояснением.
//!
//! Это код тестов (подключается только из `tests/`), но clippy не считает модуль `common`
//! тестовым: паника здесь — провал теста с пояснением (clippy.toml, S0-01).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Obj {
    Null,
    Bool(bool),
    Num(f64),
    Name(String),
    Str(Vec<u8>),
    Array(Vec<Obj>),
    Dict(BTreeMap<String, Obj>),
    Ref(u32),
    Stream(BTreeMap<String, Obj>, Vec<u8>),
    /// Оператор потока содержимого или ключевое слово.
    Keyword(String),
}

impl Obj {
    pub fn dict(&self) -> &BTreeMap<String, Obj> {
        match self {
            Obj::Dict(d) | Obj::Stream(d, _) => d,
            other => panic!("ожидался словарь, а не {other:?}"),
        }
    }
    pub fn num(&self) -> f64 {
        match self {
            Obj::Num(n) => *n,
            other => panic!("ожидалось число, а не {other:?}"),
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Obj::Name(n) => n,
            other => panic!("ожидалось имя, а не {other:?}"),
        }
    }
    pub fn array(&self) -> &[Obj] {
        match self {
            Obj::Array(a) => a,
            other => panic!("ожидался массив, а не {other:?}"),
        }
    }
    pub fn reference(&self) -> u32 {
        match self {
            Obj::Ref(r) => *r,
            other => panic!("ожидалась ссылка, а не {other:?}"),
        }
    }
    pub fn stream_data(&self) -> &[u8] {
        match self {
            Obj::Stream(_, data) => data,
            other => panic!("ожидался поток, а не {other:?}"),
        }
    }
    pub fn get(&self, key: &str) -> Option<&Obj> {
        self.dict().get(key)
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

fn is_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

pub struct Lexer<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Obj(Obj),
    ArrOpen,
    ArrClose,
    DictOpen,
    DictClose,
}

impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8], pos: usize) -> Self {
        Self { data, pos }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if is_ws(b) {
                self.pos += 1;
            } else if b == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_ws();
        self.pos >= self.data.len()
    }

    fn token(&mut self) -> Option<Tok> {
        self.skip_ws();
        let b = self.peek()?;
        match b {
            b'[' => {
                self.pos += 1;
                Some(Tok::ArrOpen)
            }
            b']' => {
                self.pos += 1;
                Some(Tok::ArrClose)
            }
            b'<' if self.data.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;
                Some(Tok::DictOpen)
            }
            b'>' if self.data.get(self.pos + 1) == Some(&b'>') => {
                self.pos += 2;
                Some(Tok::DictClose)
            }
            b'<' => {
                self.pos += 1;
                let mut hex = Vec::new();
                while let Some(c) = self.peek() {
                    self.pos += 1;
                    if c == b'>' {
                        break;
                    }
                    if c.is_ascii_hexdigit() {
                        hex.push(c);
                    }
                }
                if hex.len() % 2 == 1 {
                    hex.push(b'0');
                }
                let bytes = hex
                    .chunks(2)
                    .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
                    .collect();
                Some(Tok::Obj(Obj::Str(bytes)))
            }
            b'(' => {
                self.pos += 1;
                let mut out = Vec::new();
                let mut depth = 0;
                loop {
                    let c = self.peek().expect("строка не закрыта");
                    self.pos += 1;
                    match c {
                        b'\\' => {
                            let e = self.peek().unwrap();
                            self.pos += 1;
                            match e {
                                b'n' => out.push(b'\n'),
                                b'r' => out.push(b'\r'),
                                b't' => out.push(b'\t'),
                                b'b' => out.push(8),
                                b'f' => out.push(12),
                                b'0'..=b'7' => {
                                    let mut v = u32::from(e - b'0');
                                    for _ in 0..2 {
                                        match self.peek() {
                                            Some(d @ b'0'..=b'7') => {
                                                v = v * 8 + u32::from(d - b'0');
                                                self.pos += 1;
                                            }
                                            _ => break,
                                        }
                                    }
                                    out.push((v & 0xff) as u8);
                                }
                                b'\r' => {
                                    if self.peek() == Some(b'\n') {
                                        self.pos += 1;
                                    }
                                }
                                b'\n' => {}
                                other => out.push(other),
                            }
                        }
                        b'(' => {
                            depth += 1;
                            out.push(c);
                        }
                        b')' if depth == 0 => break,
                        b')' => {
                            depth -= 1;
                            out.push(c);
                        }
                        _ => out.push(c),
                    }
                }
                Some(Tok::Obj(Obj::Str(out)))
            }
            b'/' => {
                self.pos += 1;
                let mut name = Vec::new();
                while let Some(c) = self.peek() {
                    if is_ws(c) || is_delim(c) {
                        break;
                    }
                    self.pos += 1;
                    if c == b'#' {
                        let h = &self.data[self.pos..self.pos + 2];
                        name.push(u8::from_str_radix(std::str::from_utf8(h).unwrap(), 16).unwrap());
                        self.pos += 2;
                    } else {
                        name.push(c);
                    }
                }
                Some(Tok::Obj(Obj::Name(String::from_utf8(name).unwrap())))
            }
            _ => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if is_ws(c) || is_delim(c) {
                        break;
                    }
                    self.pos += 1;
                }
                if start == self.pos {
                    panic!("неожиданный байт {b:#x} в позиции {start}");
                }
                let word = std::str::from_utf8(&self.data[start..self.pos]).unwrap();
                Some(Tok::Obj(match word {
                    "true" => Obj::Bool(true),
                    "false" => Obj::Bool(false),
                    "null" => Obj::Null,
                    w => match w.parse::<f64>() {
                        Ok(n) if !w.starts_with(['e', 'E']) => Obj::Num(n),
                        _ => Obj::Keyword(w.to_owned()),
                    },
                }))
            }
        }
    }

    /// Следующий объект (числа `N G R` склеиваются в ссылку).
    pub fn object(&mut self) -> Option<Obj> {
        let tok = self.token()?;
        Some(self.parse_token(tok))
    }

    fn parse_token(&mut self, tok: Tok) -> Obj {
        match tok {
            Tok::Obj(Obj::Num(n)) => {
                // Ссылка «N G R»?
                let save = self.pos;
                if let Some(Tok::Obj(Obj::Num(_))) = self.token()
                    && let Some(Tok::Obj(Obj::Keyword(k))) = self.token()
                    && k == "R"
                {
                    return Obj::Ref(n as u32);
                }
                self.pos = save;
                Obj::Num(n)
            }
            Tok::Obj(o) => o,
            Tok::ArrOpen => {
                let mut items = Vec::new();
                loop {
                    match self.token().expect("массив не закрыт") {
                        Tok::ArrClose => break,
                        t => items.push(self.parse_token(t)),
                    }
                }
                Obj::Array(items)
            }
            Tok::DictOpen => {
                let mut d = BTreeMap::new();
                loop {
                    match self.token().expect("словарь не закрыт") {
                        Tok::DictClose => break,
                        Tok::Obj(Obj::Name(k)) => {
                            let v = self.object().expect("нет значения");
                            d.insert(k, v);
                        }
                        t => panic!("ключ словаря — не имя: {t:?}"),
                    }
                }
                Obj::Dict(d)
            }
            t => panic!("неожиданный токен {t:?}"),
        }
    }
}

/// Разобранный файл: объекты по номеру и словарь трейлера.
pub struct Document {
    pub objects: BTreeMap<u32, Obj>,
    pub trailer: BTreeMap<String, Obj>,
}

impl Document {
    pub fn parse(data: &[u8]) -> Self {
        assert!(data.starts_with(b"%PDF-1."), "нет заголовка PDF");
        let tail = &data[data.len().saturating_sub(64)..];
        assert!(
            tail.windows(5).any(|w| w == b"%%EOF"),
            "нет маркера конца файла"
        );
        let sx = data
            .windows(9)
            .rposition(|w| w == b"startxref")
            .expect("нет startxref");
        let mut lx = Lexer::new(data, sx + 9);
        let xref_at = lx.object().unwrap().num() as usize;
        assert!(
            data[xref_at..].starts_with(b"xref"),
            "startxref не указывает на xref"
        );
        let mut lx = Lexer::new(data, xref_at + 4);
        let first = lx.object().unwrap().num() as u32;
        let count = lx.object().unwrap().num() as u32;
        lx.skip_ws();
        let mut offsets = Vec::new();
        for i in 0..count {
            let entry = &data[lx.pos..lx.pos + 20];
            let s = std::str::from_utf8(entry).unwrap();
            let off: usize = s[0..10].parse().unwrap();
            if &s[17..18] == "n" {
                offsets.push((first + i, off));
            }
            lx.pos += 20;
        }
        match lx.object() {
            Some(Obj::Keyword(k)) if k == "trailer" => {}
            other => panic!("нет trailer: {other:?}"),
        }
        let trailer = lx.object().unwrap().dict().clone();

        let mut objects = BTreeMap::new();
        for (num, off) in offsets {
            let mut lx = Lexer::new(data, off);
            assert_eq!(
                lx.object().unwrap().num() as u32,
                num,
                "xref: номер объекта"
            );
            assert_eq!(lx.object().unwrap().num(), 0.0);
            assert_eq!(lx.object(), Some(Obj::Keyword("obj".into())));
            let value = lx.object().unwrap();
            let save = lx.pos;
            let value = match lx.object() {
                Some(Obj::Keyword(k)) if k == "stream" => {
                    let d = value.dict().clone();
                    // После «stream» — CRLF или LF.
                    let mut p = lx.pos;
                    if data[p] == b'\r' {
                        p += 1;
                    }
                    assert_eq!(data[p], b'\n');
                    p += 1;
                    let len = d["Length"].num() as usize;
                    let bytes = data[p..p + len].to_vec();
                    let mut lx2 = Lexer::new(data, p + len);
                    assert_eq!(lx2.object(), Some(Obj::Keyword("endstream".into())));
                    assert!(!d.contains_key("Filter"), "потоки без сжатия");
                    Obj::Stream(d, bytes)
                }
                _ => {
                    lx.pos = save;
                    value
                }
            };
            objects.insert(num, value);
        }
        Self { objects, trailer }
    }

    pub fn get(&self, r: u32) -> &Obj {
        self.objects
            .get(&r)
            .unwrap_or_else(|| panic!("нет объекта {r}"))
    }

    /// Значение или объект по ссылке.
    pub fn resolve<'a>(&'a self, o: &'a Obj) -> &'a Obj {
        match o {
            Obj::Ref(r) => self.get(*r),
            other => other,
        }
    }

    /// Страницы по порядку дерева (одноуровневое дерево).
    pub fn pages(&self) -> Vec<&Obj> {
        let root = self.resolve(&self.trailer["Root"]);
        let tree = self.resolve(&root.dict()["Pages"]);
        assert_eq!(tree.get("Type").unwrap().name(), "Pages");
        let kids: Vec<&Obj> = tree
            .get("Kids")
            .unwrap()
            .array()
            .iter()
            .map(|k| self.resolve(k))
            .collect();
        assert_eq!(tree.get("Count").unwrap().num() as usize, kids.len());
        kids
    }
}

/// Часть массива TJ.
#[derive(Debug, Clone, PartialEq)]
pub enum TjItem {
    Codes(Vec<u8>),
    Adjust(f64),
}

/// Отрезок текста: шрифт, кегль, матрица Tm (x, y) и массив TJ.
#[derive(Debug, Clone)]
pub struct TextSegment {
    pub font: String,
    pub size: f64,
    pub x: f64,
    pub y: f64,
    pub items: Vec<TjItem>,
}

/// Блоки BT…ET потока содержимого.
pub fn text_blocks(content: &[u8]) -> Vec<Vec<TextSegment>> {
    let mut lx = Lexer::new(content, 0);
    let mut blocks = Vec::new();
    let mut current: Option<Vec<TextSegment>> = None;
    let mut operands: Vec<Obj> = Vec::new();
    let mut font = (String::new(), 0.0);
    let mut tm = (0.0, 0.0);
    while !lx.at_end() {
        let o = lx.object().unwrap();
        let Obj::Keyword(op) = o else {
            operands.push(o);
            continue;
        };
        match op.as_str() {
            "BT" => {
                assert!(current.is_none(), "вложенный BT");
                current = Some(Vec::new());
                tm = (0.0, 0.0);
            }
            "ET" => blocks.push(current.take().expect("ET без BT")),
            "Tf" => font = (operands[0].name().to_owned(), operands[1].num()),
            "Tm" => {
                let m: Vec<f64> = operands.iter().map(Obj::num).collect();
                assert_eq!(&m[..4], &[1.0, 0.0, 0.0, 1.0], "матрица без масштаба");
                tm = (m[4], m[5]);
            }
            "TJ" => {
                let items = operands[0]
                    .array()
                    .iter()
                    .map(|i| match i {
                        Obj::Str(s) => TjItem::Codes(s.clone()),
                        Obj::Num(n) => TjItem::Adjust(*n),
                        other => panic!("в TJ: {other:?}"),
                    })
                    .collect();
                current.as_mut().expect("TJ вне BT").push(TextSegment {
                    font: font.0.clone(),
                    size: font.1,
                    x: tm.0,
                    y: tm.1,
                    items,
                });
            }
            other => panic!("неожиданный оператор {other} в содержимом"),
        }
        operands.clear();
    }
    assert!(current.is_none(), "BT без ET");
    blocks
}

/// ToUnicode: CID → текст (секции bfchar).
pub fn to_unicode(cmap: &[u8]) -> BTreeMap<u16, String> {
    let mut lx = Lexer::new(cmap, 0);
    let mut map = BTreeMap::new();
    let mut in_bfchar = false;
    let mut pending: Option<u16> = None;
    while !lx.at_end() {
        // Словари CIDSystemInfo и прочее — просто пропускаем.
        let o = lx.object().unwrap();
        match o {
            Obj::Keyword(k) if k == "beginbfchar" => in_bfchar = true,
            Obj::Keyword(k) if k == "endbfchar" => in_bfchar = false,
            Obj::Keyword(k) if k == "beginbfrange" => panic!("bfrange не ожидается"),
            Obj::Str(s) if in_bfchar => match pending.take() {
                None => {
                    assert_eq!(s.len(), 2, "код CID — 2 байта");
                    pending = Some(u16::from_be_bytes([s[0], s[1]]));
                }
                Some(cid) => {
                    let units: Vec<u16> = s
                        .chunks(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect();
                    map.insert(cid, String::from_utf16(&units).unwrap());
                }
            },
            _ => {}
        }
    }
    map
}

/// Массив `W` CID-шрифта: CID → ширина (1/1000 кегля).
pub fn widths(w: &[Obj]) -> BTreeMap<u16, f64> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < w.len() {
        let start = w[i].num() as u16;
        match &w[i + 1] {
            Obj::Array(list) => {
                for (k, v) in list.iter().enumerate() {
                    out.insert(start + k as u16, v.num());
                }
                i += 2;
            }
            Obj::Num(_) => {
                let last = w[i + 1].num() as u16;
                for c in start..=last {
                    out.insert(c, w[i + 2].num());
                }
                i += 3;
            }
            other => panic!("W: {other:?}"),
        }
    }
    out
}
