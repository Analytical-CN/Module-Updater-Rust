//! 官方仓库索引抓取校验与纯 curl 单次读取。

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use super::json::{parse_json, J};

pub(super) const INDEX_URL: &str = "https://modules.kernelsu.org/search/zh-CN.json";
pub(super) const DETAIL_BASE: &str = "https://modules.kernelsu.org/zh-CN/modules/";

pub(super) fn curl_get(
    curl: &Path,
    url: &str,
    out: &Path,
    timeout: u32,
    max_bytes: u64,
) -> Result<(), String> {
    let st = Command::new(curl)
        .arg("-4")
        .arg("-fLsS")
        .arg("-m")
        .arg(timeout.to_string())
        .arg("-o")
        .arg(out)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("无法启动 curl: {}", e))?;
    if !st.success() {
        return Err("网络请求失败".into());
    }
    let len = fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if len == 0 || len > max_bytes {
        return Err("响应大小异常".into());
    }
    Ok(())
}

pub(super) fn validate_index(text: &str) -> Result<J, String> {
    let j = parse_json(text)?;
    if j.get("schemaVersion").map(|v| v.as_i64()) != Some(1) {
        return Err("索引 schemaVersion 不匹配".into());
    }
    let mods = j.get("modules").map(|v| v.as_arr()).unwrap_or(&[]);
    if mods.is_empty() {
        return Err("索引 modules 为空".into());
    }
    if mods
        .iter()
        .any(|m| m.get("id").map(|x| x.as_str()).unwrap_or("").is_empty())
    {
        return Err("索引条目缺少 id".into());
    }
    Ok(j)
}

