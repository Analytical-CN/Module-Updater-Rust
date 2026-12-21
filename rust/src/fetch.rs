//! 网络动作：取回更新清单（经唯一探测引擎 pick_fetch）与 zip 下载（mu_download）。
//! 镜像并发探测/排序/回退/取消统一在 `probe.rs`；本模块只保留下载传输与结果归因。

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::mirrors::{expand, parse_entry};

/// 对应 mu_pick_fetch：经统一探测引擎并发抓取 update.json，返回选中的镜像名 /
/// `http_xxx` / `bad_json` / 空串（全部不可达）。有效响应按实际耗时最短胜出（同耗时按
/// 镜像表顺序）；选中的响应写入 `j.<id>.<mirror>` 供后续解析。
pub fn pick_fetch(curl: &Path, tmp: &Path, id: &str, url: &str, entries: &[String]) -> String {
    let validate = |h: &crate::probe::Hit| {
        !h.body.is_empty() && String::from_utf8_lossy(&h.body).contains("\"versionCode\"")
    };
    let hits = crate::probe::probe(
        curl,
        &crate::probe::Spec {
            url,
            method: crate::probe::Method::Get,
            entries,
            timeout_min: 1,
            timeout_max: 30,
            stop: crate::probe::Stop::FirstValid { settle_ms: 15 },
            capture_body: true,
            direct_fallback: false,
            scratch: Some(tmp),
            validate: &validate,
        },
    );
    if let Some(best) = crate::probe::fastest_valid(&hits) {
        let jf = tmp.join(format!("j.{}.{}", id, best.mirror_id));
        let _ = fs::write(&jf, &best.body);
        let pf = tmp.join(format!("p.{}.{}", id, best.mirror_id));
        let _ = fs::write(
            &pf,
            format!("{} {:.6}\n", best.http_code, best.latency_ms as f64 / 1000.0).as_bytes(),
        );
        return best.mirror_id.clone();
    }
    if let Some(h) = hits
        .iter()
        .filter(|h| {
            h.http_code.len() == 3
                && (h.http_code.starts_with('4') || h.http_code.starts_with('5'))
        })
        .min_by_key(|h| h.order)
    {
        return format!("http_{}", h.http_code);
    }
    if hits.iter().any(|h| h.http_ok) {
        return "bad_json".into();
    }
    String::new()
}

/// 下载到指定文件（仓库安装/更新共用）：成功要求 curl -f 成功且前两字节为 PK。
pub fn download_to(
    curl: &Path,
    zfile: &Path,
    efile: &Path,
    url: &str,
    tpl: Option<String>,
) -> bool {
    let tpl = match tpl {
        Some(t) if !t.is_empty() => t,
        _ => "{URL}".to_string(),
    };
    let u = expand(&tpl, url);
    let stderr = File::create(efile)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let ok = Command::new(curl)
        .arg("-4")
        .arg("-fLsS")
        .arg("-m")
        .arg("180")
        // 连接超时与低速断流：线路卡住时 20 秒无 1KB/s 即中止，避免界面长时间停在下载阶段
        .arg("--connect-timeout")
        .arg("15")
        .arg("--speed-limit")
        .arg("1024")
        .arg("--speed-time")
        .arg("20")
        .arg("-o")
        .arg(zfile)
        .arg(&u)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let mut pk = false;
    if ok {
        if let Ok(mut f) = File::open(zfile) {
            let mut b = [0u8; 2];
            if f.read_exact(&mut b).is_ok() && &b == b"PK" {
                pk = true;
            }
        }
    }
    if !pk {
        let _ = fs::remove_file(zfile);
    }
    pk
}

/// 仓库安装用：对 GitHub 下载地址经统一探测引擎并发 HEAD 选优（按耗时排序），
/// 再按顺序尝试完整下载；非 GitHub 地址仅直连。返回 (成功?, 使用的镜像名)。
pub fn download_via_mirrors(
    curl: &Path,
    zfile: &Path,
    efile: &Path,
    url: &str,
    entries: &[String],
) -> (bool, String) {
    let validate = |_h: &crate::probe::Hit| true;
    let hits = crate::probe::probe(
        curl,
        &crate::probe::Spec {
            url,
            method: crate::probe::Method::Head,
            entries,
            timeout_min: 1,
            timeout_max: 8,
            stop: crate::probe::Stop::WaitAll { extra_ms: 500 },
            capture_body: false,
            direct_fallback: false,
            scratch: None,
            validate: &validate,
        },
    );
    let mut ok: Vec<&crate::probe::Hit> = hits.iter().filter(|h| h.valid).collect();
    ok.sort_by_key(|h| (h.latency_ms, h.order));
    let mut order: Vec<(String, String)> = Vec::new();
    for h in ok {
        if !order.iter().any(|(n, _)| *n == h.mirror_id) {
            order.push((h.mirror_id.clone(), h.template.clone()));
        }
    }
    // HEAD 失败的候选（含不支持 HEAD 的镜像/直连）按原顺序兜底
    for ent in crate::probe::effective_entries(url, entries) {
        let (name, tpl, _) = parse_entry(&ent);
        if name.is_empty() {
            continue;
        }
        if !order.iter().any(|(n, _)| *n == name) {
            order.push((name, tpl));
        }
    }
    for (name, tpl) in order {
        if download_to(curl, zfile, efile, url, Some(tpl)) {
            return (true, name);
        }
    }
    (false, String::new())
}

/// 对应 mu_download：下载模块 zip 并写 DL_OK / DL_FAIL。
/// GitHub 地址统一走并发 HEAD 选最快镜像 + 依次回退，避免单个镜像/直连失效导致整包失败。
pub fn download(
    curl: &Path,
    tmp: &Path,
    id: &str,
    url: &str,
    tpl: Option<String>,
    entries: &[String],
) {
    let zfile = tmp.join(format!("z.{}", id));
    let efile = tmp.join(format!("e.{}", id));
    let pk = if crate::mirrors::is_github(url) && !entries.is_empty() {
        download_via_mirrors(curl, &zfile, &efile, url, entries).0
    } else {
        download_to(curl, &zfile, &efile, url, tpl)
    };
    let dlfile = tmp.join(format!("dl.{}", id));
    if pk {
        let _ = fs::write(&dlfile, b"DL_OK\n");
    } else {
        let _ = fs::write(&dlfile, b"DL_FAIL\n");
    }
}
