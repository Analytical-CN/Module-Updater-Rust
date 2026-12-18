//! module.prop 与更新清单（JSON）的解析，逐字对齐原 shell 实现的可观察行为。

use std::path::Path;

use crate::util::{clean_backslashes, read_text, split_lines, strip_one_cr};

/// module.prop 中被关心的五个字段。
#[derive(Default, Clone, Debug)]
pub struct Prop {
    pub id: String,
    pub name: String,
    pub version: String,
    pub version_code: String,
    pub update_json: String,
}

/// 一次读完 module.prop 的五个字段（对应 mu_parse_prop）。
pub fn parse_prop(path: &Path) -> Prop {
    parse_prop_text(&read_text(path))
}

/// 从 module.prop 文本解析（本机 zip 扫描复用）。
pub fn parse_prop_text(content: &str) -> Prop {
    let mut p = Prop::default();
    for line in split_lines(content) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let eq = match line.find('=') {
            Some(i) => i,
            None => continue,
        };
        let k = &line[..eq];
        let v = strip_one_cr(&line[eq + 1..]);
        match k {
            "id" => p.id = v.to_string(),
            "name" => p.name = v.to_string(),
            "version" => p.version = v.to_string(),
            "versionCode" => p.version_code = v.to_string(),
            "updateJson" => p.update_json = v.to_string(),
            _ => {}
        }
    }
    p
}

/// 更新清单解析结果（空串表示缺失）。
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub rcode: String,
    pub rver: String,
    pub zip: String,
    pub changelog: String,
}

fn after_key<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{}\"", key);
    s.find(&pat).map(|i| &s[i + pat.len()..])
}

fn after_first_colon(rest: &str) -> &str {
    match rest.find(':') {
        Some(i) => &rest[i + 1..],
        None => rest,
    }
}

/// 取字符串字段：冒号后第一个双引号起，到下一个双引号止。
fn string_field(s: &str, key: &str) -> Option<String> {
    let rest = after_key(s, key)?;
    let rest = after_first_colon(rest);
    let q = rest.find('"')?;
    let val = &rest[q + 1..];
    let end = val.find('"').unwrap_or(val.len());
    Some(clean_backslashes(&val[..end]))
}

/// 对应 mu_json_parse：versionCode 取第一个数字串，version / zipUrl 取字符串字段。
pub fn parse_manifest_text(s: &str) -> Manifest {
    let mut m = Manifest::default();
    if let Some(rest) = after_key(s, "versionCode") {
        let rest = after_first_colon(rest);
        if let Some(pos) = rest.find(|c: char| c.is_ascii_digit()) {
            let val = &rest[pos..];
            let end = val.find(|c: char| !c.is_ascii_digit()).unwrap_or(val.len());
            m.rcode = val[..end].to_string();
        }
    }
    if let Some(v) = string_field(s, "version") {
        m.rver = v;
    }
    if let Some(z) = string_field(s, "zipUrl") {
        m.zip = z;
    }
    m.changelog = changelog_field(s).unwrap_or_default();
    m
}

/// 读取 JSON 字符串字面量（pos 指向起始 `"`），返回 (解码值, 结束后位置)。
fn json_str_at(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(pos) != Some(&b'"') {
        return None;
    }
    let mut i = pos + 1;
    let mut out = String::new();
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            return Some((out, i + 1));
        }
        if c == b'\\' {
            i += 1;
            let e = *b.get(i)?;
            match e {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'b' => out.push('\u{8}'),
                b'f' => out.push('\u{c}'),
                b'u' => {
                    let h = s.get(i + 1..i + 5)?;
                    let v = u32::from_str_radix(h, 16).ok()?;
                    out.push(char::from_u32(v).unwrap_or(' '));
                    i += 4;
                }
                x => out.push(x as char),
            }
            i += 1;
        } else {
            let ch = s[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

/// changelog 可能是字符串或字符串数组；其它类型忽略。
fn changelog_field(s: &str) -> Option<String> {
    let rest = after_key(s, "changelog")?;
    let rest = after_first_colon(rest);
    let rest = rest.trim_start();
    if rest.starts_with('"') {
        return json_str_at(rest, 0).map(|x| x.0);
    }
    if rest.starts_with('[') {
        let mut parts = Vec::new();
        let mut i = 1usize;
        let b = rest.as_bytes();
        loop {
            while i < b.len() && (b[i] as char).is_ascii_whitespace()
                || (i < b.len() && b[i] == b',')
            {
                i += 1;
            }
            if i >= b.len() || b[i] == b']' {
                break;
            }
            if b[i] != b'"' {
                return None;
            }
            let (v, ni) = json_str_at(rest, i)?;
            parts.push(v);
            i = ni;
        }
        return Some(parts.join("\n"));
    }
    None
}

pub fn parse_manifest_file(path: &Path) -> Manifest {
    parse_manifest_text(&read_text(path))
}

/// 对应 mu_json_valid：文件非空且包含 `"versionCode"` 字样。
pub fn json_valid(path: &Path) -> bool {
    let s = read_text(path);
    s.contains("\"versionCode\"")
}
