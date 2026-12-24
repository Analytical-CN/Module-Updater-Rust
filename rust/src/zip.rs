//! 最小 ZIP 读取：只读文件尾 EOCD → 中央目录 → 根目录 module.prop 单条目。
//! 仅支持 method 0（stored）/ 8（raw deflate）、非加密、非 ZIP64；其余安全跳过。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const LOCAL_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
pub const MAX_PROP: usize = 16 * 1024;
const MAX_CD: u32 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn read_at(f: &mut File, off: u64, len: usize) -> Option<Vec<u8>> {
    let mut v = vec![0u8; len];
    f.seek(SeekFrom::Start(off)).ok()?;
    f.read_exact(&mut v).ok()?;
    Some(v)
}

/// zip 中央目录里命中的根条目元数据。
struct Entry {
    method: u16,
    csize: u64,
    usize_: u64,
    loff: u64,
}

/// 定位根目录下满足 matcher 的单个条目；仅解析文件尾 EOCD 与中央目录。
fn find_root_entry<F: Fn(&[u8]) -> bool>(f: &mut File, len: u64, matcher: F) -> Option<Entry> {
    if len < 22 {
        return None;
    }
    let tail_len = std::cmp::min(len, 65536 + 22) as usize;
    let tail = read_at(f, len - tail_len as u64, tail_len)?;
    let mut eocd: Option<usize> = None;
    let mut i = tail.len().saturating_sub(22);
    loop {
        if tail[i..i + 4] == EOCD_SIG {
            let clen = u16le(&tail, i + 20) as usize;
            if i + 22 + clen == tail.len() {
                eocd = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let e = &tail[eocd?..];
    if u16le(e, 4) != 0 || u16le(e, 6) != 0 {
        return None;
    }
    let total = u16le(e, 10) as usize;
    let cd_size = u32le(e, 12);
    let cd_off = u32le(e, 16);
    if total == 0xffff
        || cd_size == 0xffff_ffff
        || cd_off == 0xffff_ffff
        || total > MAX_ENTRIES
        || cd_size > MAX_CD
    {
        return None;
    }
    let cd_off = cd_off as u64;
    if cd_off.checked_add(cd_size as u64)? > len {
        return None;
    }
    let cd = read_at(f, cd_off, cd_size as usize)?;
    let mut p = 0usize;
    for _ in 0..total {
        if p + 46 > cd.len() || cd[p..p + 4] != CD_SIG {
            return None;
        }
        let flags = u16le(&cd, p + 8);
        let method = u16le(&cd, p + 10);
        let csize = u32le(&cd, p + 20) as u64;
        let usize_ = u32le(&cd, p + 24) as u64;
        let nlen = u16le(&cd, p + 28) as usize;
        let elen = u16le(&cd, p + 30) as usize;
        let clen = u16le(&cd, p + 32) as usize;
        let loff = u32le(&cd, p + 42) as u64;
        let next = p.checked_add(46 + nlen + elen + clen)?;
        if next > cd.len() {
            return None;
        }
        let name = &cd[p + 46..p + 46 + nlen];
        if !matcher(name) {
            p = next;
            continue;
        }
        if flags & 1 != 0 || !(method == 0 || method == 8) {
            return None;
        }
        if csize == 0xffff_ffff || usize_ == 0xffff_ffff || loff == 0xffff_ffff || csize > len {
            return None;
        }
        return Some(Entry {
            method,
            csize,
            usize_,
            loff,
        });
    }
    None
}

fn read_entry(f: &mut File, len: u64, e: &Entry, max: usize) -> Option<Vec<u8>> {
    if e.usize_ > max as u64 {
        return None;
    }
    if e.loff.checked_add(30)? > len {
        return None;
    }
    let lh = read_at(f, e.loff, 30)?;
    if lh[..4] != LOCAL_SIG {
        return None;
    }
    let lnlen = u16le(&lh, 26) as u64;
    let lelen = u16le(&lh, 28) as u64;
    let data_off = e
        .loff
        .checked_add(30)?
        .checked_add(lnlen)?
        .checked_add(lelen)?;
    if data_off.checked_add(e.csize)? > len {
        return None;
    }
    let raw = read_at(f, data_off, e.csize as usize)?;
    if e.method == 0 {
        Some(raw)
    } else {
        inflate_raw(&raw, e.usize_ as usize)
    }
}

fn read_root_file(path: &Path, name: &str, ignore_case: bool, max: usize) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let e = find_root_entry(&mut f, len, |n| {
        if ignore_case {
            n.eq_ignore_ascii_case(name.as_bytes())
        } else {
            n == name.as_bytes()
        }
    })?;
    read_entry(&mut f, len, &e, max)
}

/// 读取 zip 根目录 `module.prop` 的内容；不是模块包/损坏/不支持返回 None。
pub fn read_module_prop(path: &Path) -> Option<String> {
    let raw = read_root_file(path, "module.prop", false, MAX_PROP)?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

/// 魔数嗅探：读文件头 4 字节判断是否为 ZIP 本地文件头（`PK\x03\x04`）。
/// 用于聊天软件把模块包改成无扩展名哈希名的场景；命中后仍须走完整
/// EOCD → 中央目录 → `module.prop` 校验，避免误报。
pub fn is_zip_magic(path: &Path) -> bool {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut head = [0u8; 4];
    f.read_exact(&mut head).is_ok() && head == LOCAL_SIG
}

/// 扫描时快速判断根目录是否存在 `README.md`（不区分大小写，仅查中央目录，不解压）。
pub fn has_readme(path: &Path) -> bool {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let len = match f.metadata() {
        Ok(m) => m.len(),
        Err(_) => return false,
    };
    find_root_entry(&mut f, len, |n| n.eq_ignore_ascii_case(b"readme.md"))
        .map(|e| e.usize_ <= MAX_README as u64)
        .unwrap_or(false)
}

/// README 最大读取体积：32 KiB（避免 WebView exec 输出过长被截断），超出不显示入口。
pub const MAX_README: usize = 32 * 1024;

/// 读取 zip 根目录 README.md（不区分大小写）；不存在或不支持返回 None。
pub fn read_readme(path: &Path) -> Option<String> {
    let raw = read_root_file(path, "README.md", true, MAX_README)?;
    Some(String::from_utf8_lossy(&raw).into_owned())
}

const MAX_SCRIPT: usize = 64 * 1024;

/// 检测模块安装脚本（根目录 install.sh / customize.sh）是否依赖物理音量键交互
/// （getevent / KEY_VOLUMEUP / KEY_VOLUMEDOWN）。仅用于安装前提示与超时/无交互策略。
pub fn has_interactive_installer(path: &Path) -> bool {
    for name in ["install.sh", "customize.sh"] {
        if let Some(raw) = read_root_file(path, name, true, MAX_SCRIPT) {
            let s = String::from_utf8_lossy(&raw).to_ascii_lowercase();
            if s.contains("getevent") || s.contains("key_volumeup") || s.contains("key_volumedown")
            {
                return true;
            }
        }
    }
    false
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u32,
    n: u32,
}
impl<'a> Bits<'a> {
    fn new(d: &'a [u8]) -> Self {
        Bits {
            d,
            pos: 0,
            buf: 0,
            n: 0,
        }
    }
    fn bit(&mut self) -> Option<u32> {
        if self.n == 0 {
            if self.pos >= self.d.len() {
                return None;
            }
            self.buf = self.d[self.pos] as u32;
            self.pos += 1;
            self.n = 8;
        }
        let b = self.buf & 1;
        self.buf >>= 1;
        self.n -= 1;
        Some(b)
    }
    fn bits(&mut self, k: u32) -> Option<u32> {
        let mut v = 0u32;
        for i in 0..k {
            v |= self.bit()? << i;
        }
        Some(v)
    }
    fn align(&mut self) {
        self.buf = 0;
        self.n = 0;
    }
}

struct Huff {
    count: [u16; 16],
    sym: Vec<u16>,
}
impl Huff {
    #[allow(clippy::needless_range_loop)]
    fn build(lens: &[u8]) -> Option<Huff> {
        let mut count = [0u16; 16];
        for &l in lens {
            if l as usize > 15 {
                return None;
            }
            if l > 0 {
                count[l as usize] += 1;
            }
        }
        let mut left: i32 = 1;
        for len in 1..16 {
            left <<= 1;
            left -= count[len] as i32;
            if left < 0 {
                return None;
            }
        }
        let mut offs = [0usize; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + count[len] as usize;
        }
        let mut sym = vec![0u16; lens.len()];
        for (s, &l) in lens.iter().enumerate() {
            if l > 0 {
                let o = offs[l as usize];
                if o >= sym.len() {
                    return None;
                }
                sym[o] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Some(Huff { count, sym })
    }
    fn decode(&self, b: &mut Bits) -> Option<u16> {
        let mut code = 0u32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..16 {
            code |= b.bit()?;
            let count = self.count[len] as i32;
            if (code as i32) - count < first {
                return self
                    .sym
                    .get(index + ((code as i32) - first) as usize)
                    .copied();
            }
            index += count as usize;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn fixed_tables() -> (Huff, Huff) {
    let mut l = vec![0u8; 288];
    for (i, x) in l.iter_mut().enumerate() {
        *x = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let d = vec![5u8; 30];
    (Huff::build(&l).unwrap(), Huff::build(&d).unwrap())
}

/// raw DEFLATE 解压，输出上限 `cap`。
pub fn inflate_raw(data: &[u8], cap: usize) -> Option<Vec<u8>> {
    let mut b = Bits::new(data);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = b.bit()?;
        let ty = b.bits(2)?;
        if ty == 0 {
            b.align();
            if b.pos + 4 > b.d.len() {
                return None;
            }
            let len = u16::from_le_bytes([b.d[b.pos], b.d[b.pos + 1]]) as usize;
            let nlen = u16::from_le_bytes([b.d[b.pos + 2], b.d[b.pos + 3]]) as usize;
            b.pos += 4;
            if len != (!nlen & 0xffff) || b.pos + len > b.d.len() {
                return None;
            }
            if out.len() + len > cap {
                return None;
            }
            out.extend_from_slice(&b.d[b.pos..b.pos + len]);
            b.pos += len;
        } else if ty == 1 || ty == 2 {
            let (lh, dh) = if ty == 1 {
                fixed_tables()
            } else {
                let hlit = b.bits(5)? as usize + 257;
                let hdist = b.bits(5)? as usize + 1;
                let hclen = b.bits(4)? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    return None;
                }
                const ORD: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl = vec![0u8; 19];
                for i in 0..hclen {
                    cl[ORD[i]] = b.bits(3)? as u8;
                }
                let ch = Huff::build(&cl)?;
                let mut lens: Vec<u8> = Vec::with_capacity(hlit + hdist);
                while lens.len() < hlit + hdist {
                    let s = ch.decode(&mut b)?;
                    match s {
                        0..=15 => lens.push(s as u8),
                        16 => {
                            let prev = *lens.last()?;
                            let n = 3 + b.bits(2)? as usize;
                            for _ in 0..n {
                                lens.push(prev);
                            }
                        }
                        17 => {
                            let n = 3 + b.bits(3)? as usize;
                            lens.resize(lens.len() + n, 0);
                        }
                        18 => {
                            let n = 11 + b.bits(7)? as usize;
                            lens.resize(lens.len() + n, 0);
                        }
                        _ => return None,
                    }
                    if lens.len() > hlit + hdist {
                        return None;
                    }
                }
                (Huff::build(&lens[..hlit])?, Huff::build(&lens[hlit..])?)
            };
            loop {
                let s = lh.decode(&mut b)?;
                if s < 256 {
                    if out.len() >= cap {
                        return None;
                    }
                    out.push(s as u8);
                } else if s == 256 {
                    break;
                } else if s <= 285 {
                    let li = (s - 257) as usize;
                    let len = LEN_BASE[li] as usize + b.bits(LEN_EXT[li] as u32)? as usize;
                    let ds = dh.decode(&mut b)? as usize;
                    if ds >= 30 {
                        return None;
                    }
                    let dist = DIST_BASE[ds] as usize + b.bits(DIST_EXT[ds] as u32)? as usize;
                    if dist == 0 || dist > out.len() || out.len() + len > cap {
                        return None;
                    }
                    for _ in 0..len {
                        let c = out[out.len() - dist];
                        out.push(c);
                    }
                } else {
                    return None;
                }
            }
        } else {
            return None;
        }
        if last == 1 {
            break;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inflate_stored_and_fixed() {
        // fixed huffman: "a" literal (0x61 -> code 0x30 + 5 bits? 0x61-0x30=0x31, 8 bits MSB) 简化用 stored 块测
        // BFINAL=1,BTYPE=00,LEN=2,NLEN=fffd,"hi"
        let stored = [0x01, 0x02, 0x00, 0xfd, 0xff, b'h', b'i'];
        assert_eq!(inflate_raw(&stored, 10).unwrap(), b"hi");
        assert!(inflate_raw(&stored, 1).is_none());
    }
}
/// 校验下载到的模块安装包：ZIP 中央目录/本地头结构完整、根目录 module.prop 存在且可解压，
/// 且包内 id 与清单一致、versionCode（数字）与清单一致。用于自动更新下载后的安装前校验。
pub fn validate_module_zip(path: &Path, expect_id: &str, expect_code: &str) -> Result<(), String> {
    let mut f = File::open(path).map_err(|_| "无法打开安装包".to_string())?;
    let len = f
        .metadata()
        .map_err(|_| "无法读取安装包信息".to_string())?
        .len();
    if len < 22 {
        return Err("安装包过小，不是有效 ZIP".into());
    }
    let tail_len = std::cmp::min(len, 65536 + 22) as usize;
    let tail = read_at(&mut f, len - tail_len as u64, tail_len).ok_or("无法读取 ZIP 目录尾部")?;
    let mut eocd: Option<usize> = None;
    let mut i = tail.len().saturating_sub(22);
    loop {
        if tail[i..i + 4] == EOCD_SIG {
            let clen = u16le(&tail, i + 20) as usize;
            if i + 22 + clen == tail.len() {
                eocd = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let e = &tail[eocd.ok_or("未找到 ZIP 目录结束标记")?..];
    if u16le(e, 4) != 0 || u16le(e, 6) != 0 {
        return Err("不支持分卷 ZIP".into());
    }
    let total = u16le(e, 10) as usize;
    let cd_size = u32le(e, 12);
    let cd_off = u32le(e, 16);
    if total == 0 || total == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
        return Err("ZIP 为空或使用了不支持的 ZIP64".into());
    }
    if total > MAX_ENTRIES || cd_size > MAX_CD {
        return Err("ZIP 条目数量或目录过大".into());
    }
    let cd_off = cd_off as u64;
    if cd_off.checked_add(cd_size as u64).is_none_or(|v| v > len) {
        return Err("ZIP 中央目录越界".into());
    }
    let cd = read_at(&mut f, cd_off, cd_size as usize).ok_or("无法读取 ZIP 中央目录")?;
    let mut p = 0usize;
    let mut has_prop = false;
    for _ in 0..total {
        if p + 46 > cd.len() || cd[p..p + 4] != CD_SIG {
            return Err("ZIP 中央目录损坏".into());
        }
        let flags = u16le(&cd, p + 8);
        let method = u16le(&cd, p + 10);
        let csize = u32le(&cd, p + 20) as u64;
        let usize_ = u32le(&cd, p + 24) as u64;
        let nlen = u16le(&cd, p + 28) as usize;
        let elen = u16le(&cd, p + 30) as usize;
        let clen = u16le(&cd, p + 32) as usize;
        let loff = u32le(&cd, p + 42) as u64;
        let next = p
            .checked_add(46 + nlen + elen + clen)
            .ok_or("ZIP 中央目录长度溢出")?;
        if next > cd.len() {
            return Err("ZIP 中央目录条目越界".into());
        }
        if flags & 1 != 0 {
            return Err("ZIP 含加密条目".into());
        }
        if !(method == 0 || method == 8) {
            return Err("ZIP 使用了不支持的压缩方式".into());
        }
        if csize == 0xffff_ffff || usize_ == 0xffff_ffff || loff == 0xffff_ffff {
            return Err("ZIP64 条目不受支持".into());
        }
        if loff.checked_add(30).is_none_or(|v| v > len) {
            return Err("ZIP 条目本地头越界".into());
        }
        let lh = read_at(&mut f, loff, 30).ok_or("无法读取 ZIP 本地头")?;
        if lh[..4] != LOCAL_SIG {
            return Err("ZIP 条目本地头损坏".into());
        }
        let lnlen = u16le(&lh, 26) as u64;
        let lelen = u16le(&lh, 28) as u64;
        let data_off = loff
            .checked_add(30)
            .and_then(|v| v.checked_add(lnlen))
            .and_then(|v| v.checked_add(lelen))
            .ok_or("ZIP 条目数据偏移溢出")?;
        if data_off.checked_add(csize).is_none_or(|v| v > len) {
            return Err("ZIP 条目数据越界（可能下载不完整）".into());
        }
        let name = &cd[p + 46..p + 46 + nlen];
        if name == b"module.prop" {
            has_prop = true;
        }
        p = next;
    }
    if p != cd.len() {
        return Err("ZIP 中央目录尾部有残留数据".into());
    }
    if !has_prop {
        return Err("安装包缺少根目录 module.prop".into());
    }
    let prop_text = read_module_prop(path).ok_or("无法解压根目录 module.prop")?;
    let pr = crate::manifest::parse_prop_text(&prop_text);
    if pr.id != expect_id {
        return Err(format!(
            "模块 id 不匹配（包内 {}，期望 {}）",
            if pr.id.is_empty() {
                "空"
            } else {
                pr.id.as_str()
            },
            expect_id
        ));
    }
    if !expect_code.is_empty() && expect_code != "-" {
        let ec = crate::util::digits_or_zero(expect_code);
        let pc = crate::util::digits_or_zero(&pr.version_code);
        if ec > 0 && pc != ec {
            return Err(format!(
                "versionCode 不匹配（包内 {}，期望 {}）",
                if pr.version_code.is_empty() {
                    "空"
                } else {
                    pr.version_code.as_str()
                },
                expect_code
            ));
        }
    }
    Ok(())
}

fn extract_http_urls(s: &str, out: &mut Vec<String>) {
    let mut pos = 0usize;
    while pos < s.len() && out.len() < 12 {
        let rest = &s[pos..];
        let rel = match (rest.find("http://"), rest.find("https://")) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let start = pos + rel;
        let tail = &s[start..];
        let mut end = tail.len();
        for (i, ch) in tail.char_indices() {
            if i == 0 {
                continue;
            }
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '"' | '\'' | '`' | '>' | '<' | ')' | '(' | ';' | '|' | '}' | '\\' | '$'
                )
            {
                end = i;
                break;
            }
        }
        let mut u = &tail[..end];
        while let Some(last) = u.chars().last() {
            if matches!(last, '.' | ',' | ':' | ']' | '!') {
                u = &u[..u.len() - last.len_utf8()];
            } else {
                break;
            }
        }
        if u.len() > 7 && !out.iter().any(|x| x == u) {
            let mut cleaned = u.to_string();
            if cleaned.chars().count() > 300 {
                cleaned = cleaned.chars().take(300).collect();
            }
            out.push(cleaned);
        }
        pos = start + end.max(1);
    }
}

/// 静态扫描模块 zip 内安装脚本（任意 *.sh，最多 24 个、每个 ≤64KB）出现的 http(s) 地址；
/// 去重保序最多 12 个，只读不解压落盘，用于安装前提示将联网访问的地址。
pub fn script_urls(path: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Ok(mut f) = File::open(path) else {
        return out;
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return out;
    };
    if len < 22 {
        return out;
    }
    let tail_len = std::cmp::min(len, 65536 + 22) as usize;
    let Some(tail) = read_at(&mut f, len - tail_len as u64, tail_len) else {
        return out;
    };
    let mut eocd: Option<usize> = None;
    let mut i = tail.len().saturating_sub(22);
    loop {
        if tail[i..i + 4] == EOCD_SIG {
            let clen = u16le(&tail, i + 20) as usize;
            if i + 22 + clen == tail.len() {
                eocd = Some(i);
                break;
            }
        }
        if i == 0 {
            break;
        }
        i -= 1;
    }
    let Some(ei) = eocd else { return out };
    let e = &tail[ei..];
    if u16le(e, 4) != 0 || u16le(e, 6) != 0 {
        return out;
    }
    let total = u16le(e, 10) as usize;
    let cd_size = u32le(e, 12);
    let cd_off = u32le(e, 16);
    if total == 0 || total == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
        return out;
    }
    if total > MAX_ENTRIES || cd_size > MAX_CD {
        return out;
    }
    let cd_off = cd_off as u64;
    if cd_off.checked_add(cd_size as u64).is_none_or(|v| v > len) {
        return out;
    }
    let Some(cd) = read_at(&mut f, cd_off, cd_size as usize) else {
        return out;
    };
    let mut p = 0usize;
    let mut scanned = 0usize;
    for _ in 0..total {
        if out.len() >= 12 || scanned >= 24 {
            break;
        }
        if p + 46 > cd.len() || cd[p..p + 4] != CD_SIG {
            break;
        }
        let flags = u16le(&cd, p + 8);
        let method = u16le(&cd, p + 10);
        let csize = u32le(&cd, p + 20) as u64;
        let usize_ = u32le(&cd, p + 24) as u64;
        let nlen = u16le(&cd, p + 28) as usize;
        let elen = u16le(&cd, p + 30) as usize;
        let clen = u16le(&cd, p + 32) as usize;
        let loff = u32le(&cd, p + 42) as u64;
        let Some(next) = p.checked_add(46 + nlen + elen + clen) else {
            break;
        };
        if next > cd.len() {
            break;
        }
        let name = &cd[p + 46..p + 46 + nlen];
        let is_sh = name.len() > 3
            && name[name.len() - 3..].eq_ignore_ascii_case(b".sh");
        if is_sh
            && flags & 1 == 0
            && (method == 0 || method == 8)
            && csize <= MAX_SCRIPT as u64
            && usize_ <= MAX_SCRIPT as u64
            && loff.checked_add(30).is_none_or(|v| v <= len)
        {
            scanned += 1;
            let ent = Entry {
                method,
                csize,
                usize_,
                loff,
            };
            if let Some(raw) = read_entry(&mut f, len, &ent, MAX_SCRIPT) {
                let text = String::from_utf8_lossy(&raw);
                extract_http_urls(&text, &mut out);
            }
        }
        p = next;
    }
    out
}
