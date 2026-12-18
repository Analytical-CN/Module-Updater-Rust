//! 基础工具：时间、数值清洗、文件读写、进程可执行判断。

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 读取文件为字符串，失败返回空串（对应 shell 里 read 失败得到空值）。
pub fn read_text(path: &Path) -> String {
    match fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => String::new(),
    }
}

/// 读取文件第一行（去掉行尾换行，保留 \r；失败返回空串）。
pub fn first_line(path: &Path) -> String {
    let s = read_text(path);
    match s.find('\n') {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// 去掉字符串末尾的一个 \r（对应 shell 的 `${v%"$CR"}`）。
pub fn strip_one_cr(s: &str) -> &str {
    s.strip_suffix('\r').unwrap_or(s)
}

/// 非空且全是十进制数字时按十进制解析（对应 shell 的 `case "$x" in ''|*[!0-9]*)`）。
pub fn parse_digits(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<i64>().ok()
}

/// 同 parse_digits，非法值回落为 0。
pub fn digits_or_zero(s: &str) -> i64 {
    parse_digits(s).unwrap_or(0)
}

/// 判断路径是否可执行（shell 的 `-x`：任意执行位）。
pub fn is_exec(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// 当前秒级时间戳：btime + uptime（纯读文件，不 fork date）；失败回退系统时钟。
pub fn now_secs() -> i64 {
    let mut bt: i64 = 0;
    if let Ok(s) = fs::read_to_string("/proc/stat") {
        for line in s.lines() {
            let mut it = line.split_whitespace();
            if it.next() == Some("btime") {
                let v = it.next().unwrap_or("");
                bt = digits_or_zero(v);
                break;
            }
        }
    }
    let mut up: i64 = 0;
    if let Ok(s) = fs::read_to_string("/proc/uptime") {
        let first = s.split_whitespace().next().unwrap_or("");
        let int_part = match first.find('.') {
            Some(i) => &first[..i],
            None => first,
        };
        up = digits_or_zero(int_part);
    }
    if bt > 0 && up > 0 {
        bt + up
    } else {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

/// 把 time_total（如 0.123456）转成毫秒整数；非法输入按原逻辑回落 999/999999。
pub fn to_ms(t: &str) -> i64 {
    let (i_s, f_s) = match t.split_once('.') {
        Some((a, b)) => (a, b),
        None => (t, ""),
    };
    let i = parse_digits(i_s).unwrap_or(999);
    let mut f = String::from(f_s);
    f.push_str("000");
    let b = f.as_bytes();
    if b.len() < 3 || !(b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2].is_ascii_digit()) {
        return 999999;
    }
    i * 1000 + (b[0] - b'0') as i64 * 100 + (b[1] - b'0') as i64 * 10 + (b[2] - b'0') as i64
}

/// 去掉字符串里所有反斜杠（JSON 的 \/ 还原）。
pub fn clean_backslashes(s: &str) -> String {
    s.chars().filter(|&c| c != '\\').collect()
}

/// 逐行拆分（与 shell `while read` 语义一致：空文件零行，末尾换行不产生额外空行，保留行内 \r）。
pub fn split_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<&str> = s.split('\n').collect();
    if s.ends_with('\n') {
        v.pop();
    }
    v
}

/// 以较小的栈创建线程（扫描/探测/下载线程不做深递归，128KB 足够）。
/// 宿主与 Android 上每个线程默认栈保留 1–2MB 虚拟地址，降低栈大小可减少 vm 占用。
pub fn spawn_small<F, T>(f: F) -> std::thread::JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(160 * 1024)
        .spawn(f)
        .expect("spawn worker thread")
}
