//! 四段式自动更新选项（options.conf + KernelSU module config 回退）。
//!
//! 0=关闭，1=仅检查（自动检测并回写 module.prop 描述），2=弹窗询问，3=自动安装。
//! 旧版三段式（0=关闭 / 1=弹窗询问 / 2=自动安装）文件与 module config 在读取时
//! 自动映射到新编号（0→0、1→2、2→3），避免升级后语义错位。

use std::path::Path;

use crate::util::{is_exec, read_text, split_lines, strip_one_cr};

/// 0=关闭，1=仅检查，2=弹窗询问，3=自动安装。
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub mode: u8,
    pub prompt: bool,
    pub auto: bool,
}

impl Options {
    pub fn from_mode(mode: u8) -> Options {
        Options {
            mode,
            prompt: mode == 2,
            auto: mode == 3,
        }
    }

    /// 旧三段式编号映射为新四段式编号。
    pub fn legacy_to_new(old: u8) -> u8 {
        match old {
            1 => 2,
            2 => 3,
            _ => 0,
        }
    }
}

/// 读取指定模块 id 的 KernelSU module config 持久值（迁移旧 id 配置用）。
pub fn config_get_for(ksud: &Path, module_id: &str, key: &str) -> String {
    if !is_exec(ksud) {
        return String::new();
    }
    let out = match std::process::Command::new(ksud)
        .arg("module")
        .arg("config")
        .arg("get")
        .arg(key)
        .env("KSU_MODULE", module_id)
        .output()
    {
        Ok(o) if o.status.success() => o.stdout,
        _ => return String::new(),
    };
    let mut s = String::from_utf8_lossy(&out).into_owned();
    // 命令替换先剥掉所有尾部换行，再剥一个 \r
    while s.ends_with('\n') {
        s.pop();
    }
    if s.ends_with('\r') {
        s.pop();
    }
    s
}

/// 读取当前模块 id 的 KernelSU module config 的持久值（对应 mu_config_get）。
pub fn config_get(ksud: &Path, key: &str) -> String {
    config_get_for(ksud, crate::ctx::MODULE_ID, key)
}

/// 写入 KernelSU module config（对应 mu_config_set），静默忽略失败。
pub fn config_set(ksud: &Path, key: &str, val: &str) {
    if !is_exec(ksud) {
        return;
    }
    let _ = std::process::Command::new(ksud)
        .arg("module")
        .arg("config")
        .arg("set")
        .arg(key)
        .arg(val)
        .env("KSU_MODULE", crate::ctx::MODULE_ID)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// 判断 options.conf 是否已经写入新格式版本标记（version/schema >= 2）。
pub fn file_has_schema(opt_file: &Path) -> bool {
    if !opt_file.is_file() {
        return false;
    }
    for raw in split_lines(&read_text(opt_file)) {
        if let Some((k, v)) = split_once_eq(raw) {
            if (k == "version" || k == "schema") && strip_one_cr(v).trim() == "2" {
                return true;
            }
        }
    }
    false
}

fn split_once_eq(s: &str) -> Option<(&str, &str)> {
    s.find('=').map(|i| (&s[..i], &s[i + 1..]))
}

/// 对应 mu_options_load。
pub fn load(opt_file: &Path, ksud: &Path) -> Options {
    let mut version: u8 = 0;
    let mut mode_raw: Option<String> = None;
    let mut legacy_prompt = false;
    let mut legacy_auto = false;
    if opt_file.is_file() {
        let content = read_text(opt_file);
        for raw in split_lines(&content) {
            // IFS='=' read -r k v：k 取第一个 = 之前，v 取其余（含后续 =）
            let (k, v) = match split_once_eq(raw) {
                Some(kv) => kv,
                None => (raw, ""),
            };
            let v = strip_one_cr(v);
            match k {
                "version" | "schema" => {
                    if let Ok(n) = v.trim().parse::<u8>() {
                        version = n;
                    }
                }
                "mode" => mode_raw = Some(v.to_string()),
                "prompt" => {
                    if v == "1" {
                        legacy_prompt = true;
                    }
                }
                "auto" if v == "1" => {
                    legacy_auto = true;
                }
                _ => {}
            }
        }
    }
    let mut mode: Option<u8> = None;
    if let Some(raw) = mode_raw {
        let v = raw.trim();
        mode = if version >= 2 {
            parse_mode(v)
        } else {
            match v {
                "0" => Some(0),
                "1" => Some(2),
                "2" => Some(3),
                _ => None,
            }
        };
    }
    if mode.is_none() && (legacy_prompt || legacy_auto) {
        let old = if legacy_auto { 2 } else { 1 };
        mode = Some(Options::legacy_to_new(old));
    }
    if mode.is_none() {
        let cfg_mode = config_get(ksud, "options_mode");
        let cfg_schema = config_get(ksud, "options_schema");
        let v = cfg_mode.trim();
        mode = if cfg_schema.trim() == "2" {
            parse_mode(v)
        } else {
            match v {
                "0" => Some(0),
                "1" => Some(2),
                "2" => Some(3),
                _ => None,
            }
        };
    }
    Options::from_mode(mode.unwrap_or(0))
}

/// 严格白名单：只接受 "0" / "1" / "2" / "3"。
pub fn parse_mode(v: &str) -> Option<u8> {
    match v.trim() {
        "0" => Some(0),
        "1" => Some(1),
        "2" => Some(2),
        "3" => Some(3),
        _ => None,
    }
}

/// 对应 options.sh 的 `mu_out "mode=$M" > "$MU_OPT_FILE"`；写入带版本标记的新格式。
pub fn save_mode(opt_file: &Path, mode: u8) -> bool {
    use std::io::Write;
    match std::fs::File::create(opt_file) {
        Ok(mut f) => f
            .write_all(format!("version=2\nmode={}\n", mode).as_bytes())
            .is_ok(),
        Err(_) => false,
    }
}

/// 读模块根开关文件，缺失时回退 KernelSU module config，默认 0。
pub fn flag_value(file: &Path, ksud: &Path, key: &str) -> u8 {
    let t = read_text(file);
    if let Some(v) = parse_switch(t.trim()) {
        return v;
    }
    parse_switch(&config_get(ksud, key)).unwrap_or(0)
}

/// 严格解析 0/1 开关值。
pub fn parse_switch(v: &str) -> Option<u8> {
    match v.trim() {
        "0" => Some(0),
        "1" => Some(1),
        _ => None,
    }
}

/// 严格解析 0/1 开关值（历史命名，等价于 parse_switch）。
pub fn parse_boot_check(v: &str) -> Option<u8> {
    parse_switch(v)
}
