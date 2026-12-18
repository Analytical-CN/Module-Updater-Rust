//! 模块描述回写：优先 KernelSU 官方 override.description，旧版回退整行改写 module.prop。

use std::fs;
use std::path::{Path, PathBuf};

use crate::lock::Lock;
use crate::manifest::parse_prop;
use crate::util::is_exec;

pub struct Desc {
    pub root: PathBuf,
    pub ksud: PathBuf,
    pub last: Option<String>,
    pub mode: Option<String>,
    pub id: Option<String>,
}

impl Desc {
    pub fn new(root: PathBuf, ksud: PathBuf) -> Desc {
        Desc {
            root,
            ksud,
            last: None,
            mode: None,
            id: None,
        }
    }
}

/// 对应 mu_desc_set。lock_held 由调用方通过 `lock` 传入（update 安装阶段已持锁）。
pub fn set(desc: &mut Desc, lock: &mut Lock, value: &str, tmp_dir: &Path) {
    if desc.last.as_deref() == Some(value) {
        return;
    }
    // 原逻辑先记下本次描述再尝试拿锁：拿不到锁也不会在同一进程里重复尝试
    desc.last = Some(value.to_string());
    let mut locked = false;
    if !lock.held {
        if !lock.acquire(1) {
            return;
        }
        locked = true;
    }
    let p = desc.root.join("module.prop");
    if desc.mode.as_deref() != Some("prop") && p.is_file() {
        let id = match desc.id.as_deref() {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => {
                let p_id = parse_prop(&p).id;
                desc.id = Some(p_id.clone());
                p_id
            }
        };
        if !id.is_empty() && is_exec(&desc.ksud) {
            let ok = std::process::Command::new(&desc.ksud)
                .arg("module")
                .arg("config")
                .arg("set")
                .arg("override.description")
                .arg(value)
                .env("KSU_MODULE", &id)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                desc.mode = Some("config".to_string());
                if locked {
                    lock.release();
                }
                return;
            }
        }
        desc.mode = Some("prop".to_string());
    }
    if p.is_file() {
        let content = crate::util::read_text(&p);
        let new_content = rewrite_description(&content, value);
        let tmp = tmp_dir.join("mu.prop.new");
        if fs::write(&tmp, new_content.as_bytes()).is_ok() {
            // 与原逻辑一致：先写临时文件，再覆盖回 module.prop（保留 inode）
            let _ = fs::write(&p, new_content.as_bytes());
        }
        let _ = fs::remove_file(&tmp);
    }
    if locked {
        lock.release();
    }
}

/// 对应 awk `/^description[[:space:]]*=/ { $0 = "description=" d } { print }`。
/// 行首必须紧贴 description；没有 description 行时不追加；非空输入输出总是以换行结尾。
pub fn rewrite_description(content: &str, value: &str) -> String {
    let lines = crate::util::split_lines(content);
    if lines.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for line in lines {
        if is_description_line(line) {
            out.push_str("description=");
            out.push_str(value);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn is_description_line(line: &str) -> bool {
    match line.strip_prefix("description") {
        Some(rest) => {
            let rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            rest.starts_with('=')
        }
        None => false,
    }
}

/// 对应 mu_desc_scan_result：检测结束后的摘要文案。
pub fn scan_result_text(done: i64, upd: i64, err: i64, stg: i64) -> String {
    if done == 0 {
        return "没有模块声明更新清单（updateJson），无需检测".to_string();
    }
    if upd > 0 {
        let mut desc = format!("{} 个模块待更新 · 打开 WebUI 更新", upd);
        if err > 0 {
            desc.push_str(&format!(" · {} 个无法确认", err));
        }
        if stg > 0 {
            desc.push_str(&format!(" · {} 个待重启生效", stg));
        }
        return desc;
    }
    let mut desc = String::new();
    if err > 0 {
        desc = format!("未发现更新 · {} 个无法确认（镜像或清单异常）", err);
    }
    if stg > 0 {
        if !desc.is_empty() {
            desc.push_str(&format!(" · {} 个待重启生效", stg));
        } else if stg >= done {
            desc = format!("{} 个模块已暂存待重启", stg);
        } else {
            desc = format!("{} 个待重启生效 · 其余 {} 个已是最新", stg, done - stg);
        }
    }
    if desc.is_empty() {
        desc = format!("全部 {} 个已检测模块均是最新", done);
    }
    desc
}

/// 供独立子任务（后台线程/子进程）构造自己的 Desc，等价于原 shell 子壳里的独立状态。
pub fn detached(root: &Path, ksud: &Path) -> Desc {
    Desc::new(root.to_path_buf(), ksud.to_path_buf())
}
