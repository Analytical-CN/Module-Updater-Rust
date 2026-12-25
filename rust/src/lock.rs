//! 跨进程互斥锁：原子 mkdir 做锁，owner 记录 pid + 启动秒，进程死亡或超 15 分钟视为陈旧锁。

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crate::util::{digits_or_zero, now_secs, read_text};

pub struct Lock {
    pub dir: PathBuf,
    pub held: bool,
}

impl Lock {
    pub fn new(dir: PathBuf) -> Lock {
        Lock { dir, held: false }
    }

    /// 尝试拿锁（最多轮询 max 次，每次间隔 1 秒）；已持有则直接成功。
    pub fn acquire(&mut self, max: u32) -> bool {
        if self.held {
            return true;
        }
        let mut i: u32 = 0;
        loop {
            if fs::create_dir(&self.dir).is_ok() {
                let now = now_secs();
                let owner = format!("{} {}\n", std::process::id(), now);
                let _ = fs::write(self.dir.join("owner"), owner);
                self.held = true;
                return true;
            }
            // 读 owner：命令替换会剥掉尾部换行
            let mut owner = read_text(&self.dir.join("owner"));
            while owner.ends_with('\n') {
                owner.pop();
            }
            let (pid_s, ts_s) = match owner.find(' ') {
                Some(i) => (&owner[..i], &owner[owner.rfind(' ').unwrap() + 1..]),
                None => (owner.as_str(), owner.as_str()),
            };
            let pid = digits_or_zero(pid_s);
            let ts = digits_or_zero(ts_s);
            let now = now_secs();
            if stale(pid, ts, now) {
                let _ = fs::remove_dir_all(&self.dir);
                continue;
            }
            i += 1;
            if i >= max {
                return false;
            }
            thread::sleep(Duration::from_secs(1));
        }
    }

    pub fn release(&mut self) {
        if !self.held {
            return;
        }
        let _ = fs::remove_dir_all(&self.dir);
        self.held = false;
    }
}

/// 只读判断锁目录当前是否被有效持有（不创建、不清理、不等待）。
pub fn is_held(dir: &std::path::Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let owner = read_text(&dir.join("owner"));
    let owner = owner.trim();
    let (pid_s, ts_s) = match owner.find(' ') {
        Some(i) => (&owner[..i], owner[i + 1..].trim()),
        None => (owner, ""),
    };
    !stale(digits_or_zero(pid_s), digits_or_zero(ts_s), now_secs())
}

/// 陈旧判定：对应 `! kill -0 pid || (ts>0 && now>0 && now-ts>900)`。
/// pid=0 时 `kill -0 0` 作用于自身进程组恒成功，按存活处理。
fn stale(pid: i64, ts: i64, now: i64) -> bool {
    let alive = if pid == 0 {
        true
    } else {
        std::path::Path::new("/proc").join(pid.to_string()).exists()
    };
    !alive || (ts > 0 && now > 0 && now - ts > 900)
}
