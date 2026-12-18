//! ksud 安装公共管线（update / install-zips / repo-install 共用）。

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::util::{read_text, split_lines};

pub struct InstRes {
    pub ok: bool,
    pub lines: Vec<String>,
}

/// 调用 `ksud module install <zpath>`，输出写到 `tmp/out.<key>`，返回前 `limit` 行输出。
pub fn install_archive(ksud: &Path, tmp: &Path, key: &str, zpath: &Path, limit: usize) -> InstRes {
    let outfile = tmp.join(format!("out.{}", key));
    let ok = match File::create(&outfile) {
        Ok(f) => {
            let f2 = f.try_clone().ok();
            let mut cmd = Command::new(ksud);
            cmd.arg("module").arg("install").arg(zpath);
            cmd.stdin(Stdio::null()).stdout(Stdio::from(f));
            if let Some(f2) = f2 {
                cmd.stderr(Stdio::from(f2));
            } else {
                cmd.stderr(Stdio::null());
            }
            cmd.status().map(|s| s.success()).unwrap_or(false)
        }
        Err(_) => false,
    };
    let content = read_text(&outfile);
    let _ = fs::remove_file(&outfile);
    let lines = split_lines(&content)
        .iter()
        .take(limit)
        .map(|s| s.to_string())
        .collect();
    InstRes { ok, lines }
}
