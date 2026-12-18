//! 三段式自动更新选项（options.conf + KernelSU module config 回退）。

use std::path::Path;

use crate::util::{is_exec, read_text, split_lines, strip_one_cr};

/// 0=关闭，1=弹窗询问，2=自动安装。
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
            prompt: mode == 1,
            auto: mode == 2,
        }
    }
}

/// 读取 KernelSU module config 的持久值（对应 mu_config_get）。
pub fn config_get(ksud: &Path, key: &str) -> String {
    if !is_exec(ksud) {
        return String::new();
    }
    let out = match std::process::Command::new(ksud)
        .arg("module")
        .arg("config")
        .arg("get")
        .arg(key)
        .env("KSU_MODULE", "module_updater")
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
        .env("KSU_MODULE", "module_updater")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// 对应 mu_options_load。
pub fn load(opt_file: &Path, ksud: &Path) -> Options {
    let mut mode: Option<u8> = None;
    let mut prompt = false;
    let mut auto = false;
    if opt_file.is_file() {
        let content = read_text(opt_file);
        for raw in split_lines(&content) {
            // IFS='=' read -r k v：k 取第一个 = 之前，v 取其余（含后续 =）
            let (k, v) = match raw.find('=') {
                Some(i) => (&raw[..i], &raw[i + 1..]),
                None => (raw, ""),
            };
            let v = strip_one_cr(v);
            match k {
                "mode" => {
                    if let Some(n) = parse_mode(v) {
                        mode = Some(n);
                    }
                }
                "prompt" => {
                    if v == "1" {
                        prompt = true;
                    }
                }
                "auto" if v == "1" => {
                    auto = true;
                }
                _ => {}
            }
        }
    }
    if mode.is_none() && !prompt && !auto {
        if let Some(n) = parse_mode(&config_get(ksud, "options_mode")) {
            mode = Some(n);
        }
    }
    let mode = match mode {
        Some(m) => m,
        None => {
            if auto {
                2
            } else if prompt {
                1
            } else {
                0
            }
        }
    };
    Options::from_mode(mode)
}

/// 严格白名单：只接受 "0" / "1" / "2"。
pub fn parse_mode(v: &str) -> Option<u8> {
    match v {
        "0" => Some(0),
        "1" => Some(1),
        "2" => Some(2),
        _ => None,
    }
}

/// 对应 options.sh 的 `mu_out "mode=$M" > "$MU_OPT_FILE"`。
pub fn save_mode(opt_file: &Path, mode: u8) -> bool {
    use std::io::Write;
    match std::fs::File::create(opt_file) {
        Ok(mut f) => f.write_all(format!("mode={}\n", mode).as_bytes()).is_ok(),
        Err(_) => false,
    }
}

/// 读 options.sh get 的 stdout（"OPT=n"）——仅供 hotinstall 兼容路径内部使用。
pub fn get_output_line(opt_file: &Path, ksud: &Path) -> String {
    let o = load(opt_file, ksud);
    format!("OPT={}", o.mode)
}

/// 把 "OPT=n" 解析回 mode（非 0/1/2 返回 None）。
pub fn parse_opt_line(line: &str) -> Option<u8> {
    line.strip_prefix("OPT=").and_then(parse_mode)
}

/// 严格解析 0/1 开关值。
pub fn parse_boot_check(v: &str) -> Option<u8> {
    match v.trim() {
        "0" => Some(0),
        "1" => Some(1),
        _ => None,
    }
}
