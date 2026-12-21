//! 检测链路：收集模块、并发扫描、结果文件与流式输出、汇总缓存、进度快照与描述更新。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use crate::ctx::Paths;
use crate::desc;
use crate::fetch;
use crate::lock::Lock;
use crate::manifest::{parse_manifest_file, parse_prop};
use crate::mirrors;
use crate::state;
use crate::util::{digits_or_zero, first_line, read_text, split_lines, strip_one_cr};

/// 声明了 updateJson 的模块条目。
#[derive(Clone, Debug)]
pub struct ModEntry {
    pub id: String,
    pub name: String,
    pub lver: String,
    pub lcode: String,
    pub uj: String,
}

/// 单个模块的检测结果行（9 列，与 res.<id> / result.tsv 同构）。
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub lver: String,
    pub lcode: String,
    pub rver: String,
    pub rcode: String,
    pub mirror: String,
    pub status: String,
    pub zipurl: String,
}

impl Row {
    pub fn from_line(line: &str) -> Row {
        let mut f: Vec<&str> = line.splitn(9, '\t').collect();
        while f.len() < 9 {
            f.push("");
        }
        Row {
            id: f[0].to_string(),
            name: f[1].to_string(),
            lver: f[2].to_string(),
            lcode: f[3].to_string(),
            rver: f[4].to_string(),
            rcode: f[5].to_string(),
            mirror: f[6].to_string(),
            status: f[7].to_string(),
            zipurl: f[8].to_string(),
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.id,
            self.name,
            self.lver,
            self.lcode,
            self.rver,
            self.rcode,
            self.mirror,
            self.status,
            self.zipurl
        )
    }

    /// 前 8 列（不含 zipUrl），流式输出与 LOG/MOD 协议共用。
    pub fn line8(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.id,
            self.name,
            self.lver,
            self.lcode,
            self.rver,
            self.rcode,
            self.mirror,
            self.status
        )
    }
}

/// 读取有效的暂存清单：`modules_update/<id>/module.prop` 存在且 id 匹配。
/// 仅残留 `modules/<id>/update` 标记或空目录不算待重启（用户手动删掉暂存内容后的脏状态）。
/// 若暂存版本/versionCode 与当前已装 module.prop 完全一致（同版本热安装/重装残留），
/// 视为已生效、不需要重启，不再计为待重启。
pub fn staged_prop(paths: &Paths, id: &str) -> Option<crate::manifest::Prop> {
    let p = paths.modules_update_dir.join(id).join("module.prop");
    if !p.is_file() {
        return None;
    }
    let pr = crate::manifest::parse_prop(&p);
    if pr.id != id {
        return None;
    }
    let inst = crate::manifest::parse_prop(&paths.modules_dir.join(id).join("module.prop"));
    let sc = pr.version_code.trim();
    if inst.id == id
        && !sc.is_empty()
        && sc == inst.version_code.trim()
        && pr.version.trim() == inst.version.trim()
    {
        return None;
    }
    Some(pr)
}

/// 真实待重启判定：存在有效的 `modules_update/<id>/module.prop`（id 匹配且与已装版本不同）。
pub fn is_staged(paths: &Paths, id: &str) -> bool {
    staged_prop(paths, id).is_some()
}

/// 安装前修复脏的待重启状态：若没有有效暂存清单，清掉残留的 modules_update/<id> 壳目录与
/// modules/<id>/update 标记，避免 UI 继续误报“待重启”或阻碍重新安装。
pub fn repair_stale_staged(paths: &Paths, id: &str) -> bool {
    if id.is_empty() || is_staged(paths, id) {
        return false;
    }
    let mut repaired = false;
    let upd = paths.modules_update_dir.join(id);
    if upd.is_dir() && fs::remove_dir_all(&upd).is_ok() {
        repaired = true;
    }
    let flag = paths.modules_dir.join(id).join("update");
    if flag.is_file() && fs::remove_file(&flag).is_ok() {
        repaired = true;
    }
    repaired
}

/// 对应 mu_parse_prop + mu_collect：收集声明了 updateJson 的模块，写 mods.tsv。
pub fn collect(paths: &Paths) -> Vec<ModEntry> {
    let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&paths.modules_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            dirs.push((name, e.path()));
        }
    }
    dirs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut mods = Vec::new();
    let mut buf = String::new();
    for (dir_name, dir) in dirs {
        let f = dir.join("module.prop");
        if !f.is_file() {
            continue;
        }
        if dir.join("remove").exists() {
            continue;
        }
        let prop = parse_prop(&f);
        if prop.update_json.is_empty() {
            continue;
        }
        let id = dir_name;
        let name = if prop.name.is_empty() {
            id.clone()
        } else {
            prop.name
        };
        buf.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            id, name, prop.version, prop.version_code, prop.update_json
        ));
        mods.push(ModEntry {
            id,
            name,
            lver: prop.version,
            lcode: prop.version_code,
            uj: prop.update_json,
        });
    }
    let _ = fs::write(paths.tmp_dir.join("mods.tsv"), buf.as_bytes());
    mods
}

fn write_res(tmp_dir: &Path, row: &Row) {
    let out = tmp_dir.join(format!("res.{}", row.id));
    let tmp = tmp_dir.join(format!("res.{}.tmp", row.id));
    if fs::write(&tmp, format!("{}\n", row.line()).as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &out);
    }
}

fn file_nonempty(p: &Path) -> bool {
    fs::metadata(p)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false)
}

/// 对应 mu_check_one：根据 pick / j 文件生成 res.<id>。
pub fn check_one(paths: &Paths, m: &ModEntry) {
    let tmp_dir = &paths.tmp_dir;
    let mut row = Row {
        id: m.id.clone(),
        name: m.name.clone(),
        lver: m.lver.clone(),
        lcode: m.lcode.clone(),
        ..Row::default()
    };
    let pick_raw = first_line(&tmp_dir.join(format!("pick.{}", m.id)));
    let mirror = strip_one_cr(&pick_raw).to_string();
    if mirror.is_empty() {
        row.rver = "-".into();
        row.rcode = "-".into();
        row.mirror = "-".into();
        row.status = "no_mirror".into();
        row.zipurl = "-".into();
        write_res(tmp_dir, &row);
        return;
    }
    if mirror.starts_with("http_") || mirror == "bad_json" {
        let status = if mirror == "bad_json" {
            "fetch_fail".to_string()
        } else {
            mirror.clone()
        };
        row.rver = "-".into();
        row.rcode = "-".into();
        row.mirror = "-".into();
        row.status = status;
        row.zipurl = "-".into();
        write_res(tmp_dir, &row);
        return;
    }
    let jf = tmp_dir.join(format!("j.{}.{}", m.id, mirror));
    if !file_nonempty(&jf) {
        row.rver = "-".into();
        row.rcode = "-".into();
        row.mirror = mirror.clone();
        row.status = "fetch_fail".into();
        row.zipurl = "-".into();
        write_res(tmp_dir, &row);
        return;
    }
    let mf = parse_manifest_file(&jf);
    // 更新说明侧车（空则删旧文件）
    let chgf = tmp_dir.join(format!("chg.{}", m.id));
    if mf.changelog.trim().is_empty() {
        let _ = fs::remove_file(&chgf);
    } else {
        let _ = fs::write(&chgf, mf.changelog.as_bytes());
    }
    let rcode = mf.rcode;
    let rver = if mf.rver.is_empty() {
        "-".into()
    } else {
        mf.rver
    };
    let zipurl = if mf.zip.is_empty() {
        "-".into()
    } else {
        mf.zip
    };
    let lc = digits_or_zero(&m.lcode);
    let rc = digits_or_zero(&rcode);
    let mut status = "latest";
    if rc > lc {
        status = if zipurl == "-" { "no_zip" } else { "update" };
    }
    let mut out_rver = rver;
    let mut out_rcode = rcode;
    // KernelSU 已暂存新版本（重启生效）：不重复下载、不重复安装。
    // 待重启显示的版本必须以暂存清单为准（上游 update.json 可能仍指向旧版本）。
    if let Some(sp) = staged_prop(paths, &m.id) {
        status = "staged";
        if !sp.version.is_empty() {
            out_rver = sp.version;
        }
        if !sp.version_code.is_empty() {
            out_rcode = sp.version_code;
        }
    }
    row.rver = out_rver;
    row.rcode = out_rcode;
    row.mirror = mirror;
    row.status = status.to_string();
    row.zipurl = zipurl;
    write_res(tmp_dir, &row);
}

/// 对应 mu_stream_emit：把一个已完成模块（8 列）追加到流式文件。
pub fn stream_emit(paths: &Paths, id: &str) {
    let f = paths.tmp_dir.join(format!("res.{}", id));
    if !f.is_file() {
        return;
    }
    let content = read_text(&f);
    let line = match content.find('\n') {
        Some(i) => &content[..i],
        None => content.as_str(),
    };
    let row = Row::from_line(line);
    if row.id.is_empty() || row.id == crate::ctx::MODULE_ID {
        return;
    }
    if let Ok(mut fh) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&paths.stream_file)
    {
        let _ = fh.write_all(format!("{}\n", row.line8()).as_bytes());
    }
}

/// 对应 mu_tally：统计 tmp 下 res.* 的状态分布。
pub fn tally(tmp_dir: &Path) -> (i64, i64, i64, i64) {
    let mut done = 0i64;
    let mut upd = 0i64;
    let mut err = 0i64;
    let mut stg = 0i64;
    if let Ok(rd) = fs::read_dir(tmp_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with("res.") {
                continue;
            }
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            done += 1;
            let content = read_text(&p);
            let line = match content.find('\n') {
                Some(i) => &content[..i],
                None => content.as_str(),
            };
            let row = Row::from_line(line);
            match row.status.as_str() {
                "update" => upd += 1,
                "staged" => stg += 1,
                s if s == "no_mirror"
                    || s == "fetch_fail"
                    || s == "no_zip"
                    || s.starts_with("http_") =>
                {
                    err += 1
                }
                _ => {}
            }
        }
    }
    (done, upd, err, stg)
}

/// 对应 mu_aggregate：按 mods.tsv 顺序拼接各 res.<id> 到 result.tsv。
pub fn aggregate(paths: &Paths, mods: &[ModEntry]) {
    let mut out = String::new();
    for m in mods {
        let f = paths.tmp_dir.join(format!("res.{}", m.id));
        if !f.is_file() {
            continue;
        }
        let content = read_text(&f);
        for l in split_lines(&content) {
            out.push_str(l);
            out.push('\n');
        }
    }
    let _ = fs::write(paths.tmp_dir.join("result.tsv"), out.as_bytes());
}

/// 对应 mu_result_cache：把 result.tsv 每行截成 8 列写入 MU_RESULT（原子替换）。
pub fn result_cache(paths: &Paths) {
    let content = read_text(&paths.tmp_dir.join("result.tsv"));
    let mut buf = String::new();
    for l in split_lines(&content) {
        let row = Row::from_line(l);
        if row.id.is_empty() {
            continue;
        }
        buf.push_str(&row.line());
        buf.push('\n');
    }
    let tmp = format!("{}.{}", paths.result_file.display(), std::process::id());
    if fs::write(&tmp, buf.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.result_file);
    }
}

/// 扫描统计。
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub done: i64,
    pub upd: i64,
    pub err: i64,
    pub stg: i64,
    pub mod_total: i64,
}

fn truncate_stream(paths: &Paths) {
    let _ = fs::write(&paths.stream_file, b"");
}

fn scan_all(paths: Paths, mods: Vec<ModEntry>, entries: Vec<String>, prefetch: bool) {
    let mut handles = Vec::new();
    for m in mods {
        let paths = paths.clone();
        let entries = entries.clone();
        handles.push(crate::util::spawn_small(move || {
            let tmp_dir = paths.tmp_dir.clone();
            let pick = fetch::pick_fetch(&paths.curl, &tmp_dir, &m.id, &m.uj, &entries);
            let _ = fs::write(tmp_dir.join(format!("pick.{}", m.id)), pick.as_bytes());
            check_one(&paths, &m);
            stream_emit(&paths, &m.id);
            let _ = fs::write(tmp_dir.join(format!("done.{}", m.id)), b"");
            if prefetch && tmp_dir.join(format!("res.{}", m.id)).is_file() {
                let content = read_text(&tmp_dir.join(format!("res.{}", m.id)));
                let line = match content.find('\n') {
                    Some(i) => &content[..i],
                    None => content.as_str(),
                };
                let row = Row::from_line(line);
                if row.status == "update" && row.zipurl != "-" {
                    let tpl = mirrors::mirror_tpl(&entries, &row.mirror);
                    fetch::download(&paths.curl, &tmp_dir, &row.id, &row.zipurl, tpl, &entries);
                }
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let _ = fs::write(paths.tmp_dir.join("scan.done"), b"");
}

/// 对应 mu_scan_live：带回写进度描述/状态文件的全量检测。
/// 返回 None 表示临时目录初始化失败。
pub fn scan_live(ctx: &mut crate::ctx::Ctx, prefetch: bool, guard_max: u64) -> Option<Stats> {
    if !ctx.init_tmp() {
        return None;
    }
    let paths = ctx.paths.clone();
    if !ctx.mirrors.loaded {
        ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    }
    let entries = ctx.mirrors.entries.clone();
    let mods = collect(&paths);
    let total_mod = mods.len() as i64;
    let tmp_dir = paths.tmp_dir.clone();

    truncate_stream(&paths);

    // 初始描述在独立线程写（对应原实现的 `( mu_desc_set ... ) &`），不占检测关键路径
    let init_desc = {
        let paths = paths.clone();
        crate::util::spawn_small(move || {
            let mut d = desc::detached(&paths.root, &paths.ksud);
            let mut lock = Lock::new(paths.lock_dir.clone());
            desc::set(
                &mut d,
                &mut lock,
                "检查中……——当前至少有 0 个模块需要更新",
                &paths.tmp_dir,
            );
        })
    };

    state::write(&paths.state_file, "checking", 0, total_mod, 0, 0, 0, 0, 0);

    let (done_tx, done_rx) = mpsc::channel::<()>();
    let scan_handle = {
        let paths = paths.clone();
        let mods2 = mods.clone();
        let entries2 = entries.clone();
        crate::util::spawn_small(move || {
            scan_all(paths, mods2, entries2, prefetch);
            let _ = done_tx.send(());
        })
    };

    let mut init_desc = Some(init_desc);
    let mut last = (-1i64, -1i64, -1i64, -1i64);
    let mut guard: u64 = 0;
    let mut finished = false;
    loop {
        let (done, upd, err, stg) = tally(&tmp_dir);
        if (upd, err, done, stg) != last {
            last = (upd, err, done, stg);
            state::write(
                &paths.state_file,
                "checking",
                done,
                total_mod,
                upd,
                err,
                0,
                0,
                stg,
            );
            if upd > 0 || err > 0 {
                // 先等初始描述落盘再写进度，避免两条描述互相覆盖（原 shell 子壳竞态）
                if let Some(h) = init_desc.take() {
                    let _ = h.join();
                }
                let text = format!("检查中……——当前至少有 {} 个模块需要更新", upd);
                desc::set(&mut ctx.desc, &mut ctx.lock, &text, &tmp_dir);
            }
        }
        // 扫描完成立即唤醒（不必等满 50ms 轮询间隔）；超时则每 50ms 检查一次 guard
        match done_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                finished = true;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                guard += 1;
                if guard >= guard_max {
                    break;
                }
            }
        }
    }
    if finished {
        let _ = scan_handle.join();
    }
    if let Some(h) = init_desc.take() {
        let _ = h.join();
    }

    let (done, upd, err, stg) = tally(&tmp_dir);
    aggregate(&paths, &mods);
    Some(Stats {
        done,
        upd,
        err,
        stg,
        mod_total: total_mod,
    })
}

/// 读取 result.tsv 的全部行（供 check / update 输出 MOD 行与后续阶段使用）。
pub fn read_result_rows(paths: &Paths) -> Vec<Row> {
    let content = read_text(&paths.tmp_dir.join("result.tsv"));
    let mut v = Vec::new();
    for l in split_lines(&content) {
        let r = Row::from_line(l);
        if r.id.is_empty() {
            continue;
        }
        v.push(r);
    }
    v
}

/// 供 update 预取逻辑过滤：某个 id 的下载结果（DL_OK / DL_FAIL / 空）。
pub fn read_dl(paths: &Paths, id: &str) -> String {
    first_line(&paths.tmp_dir.join(format!("dl.{}", id)))
}

/// 把本次检测到的更新说明汇总写入侧车文件（仅 status=update 的模块）。
pub fn write_changelog_cache(paths: &Paths, rows: &[Row]) {
    let mut out = String::new();
    for r in rows {
        if r.status != "update" {
            continue;
        }
        let raw = read_text(&paths.tmp_dir.join(format!("chg.{}", r.id)));
        if raw.trim().is_empty() {
            continue;
        }
        let mut collapsed = String::new();
        let mut sp = false;
        for c in raw.chars() {
            if c == '\n' || c == '\r' || c == '\t' || c == ' ' {
                if !sp && !collapsed.is_empty() {
                    collapsed.push(' ');
                }
                sp = true;
            } else if !c.is_control() {
                collapsed.push(c);
                sp = false;
            }
        }
        let txt: String = collapsed.trim().chars().take(300).collect();
        if txt.is_empty() {
            continue;
        }
        let line = format!("{}\t{}\n", r.id, txt);
        if out.len() + line.len() > 8192 {
            break;
        }
        out.push_str(&line);
    }
    let tmp = format!("{}.tmp", paths.changelog_file.display());
    if fs::write(&tmp, out.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.changelog_file);
    }
}
