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
    let mut p = Prop::default();
    let content = read_text(path);
    for line in split_lines(&content) {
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
    m
}

pub fn parse_manifest_file(path: &Path) -> Manifest {
    parse_manifest_text(&read_text(path))
}

/// 对应 mu_json_valid：文件非空且包含 `"versionCode"` 字样。
pub fn json_valid(path: &Path) -> bool {
    let s = read_text(path);
    s.contains("\"versionCode\"")
}
