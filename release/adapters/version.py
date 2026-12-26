"""工程版本适配器（规范 §3 v0.3.1，前缀版 Beta<N>/Release<N>）——全局连续编号。

框架版本（FRAMEWORK_VERSION）：
  dev     -> Beta<N>      例：Beta3003
  release -> Release<N>   例：Release3003
编号规则：N 每次 +1（1001,1002,…），发正式版不跳千位、不回退；正式版号 = 被发布包的实际编号。
  baseline 存本段起点号（十进制数字串，如 "3003"），由框架从 version-state/baseline.json 注入；
  dev     N = baseline + dev_seq - 1（dev_seq 首次为 1 → N 即基线本身）；
  release N = baseline + max(dev_seq, 1) - 1（= 最近验证通过的 dev 包号，tag/zip 与包同号）；
  bump(baseline, cursor)：已发布包号 P = baseline + dev_seq - 1，下一段起点 nb = P + 1；
      单参调用（旧框架/沙箱检查 5）退化为 baseline + 1。
resolve(N) 的 baseline 字段取 str(N)：段首版本恰等于游标基线，满足沙箱检查 4；
同段后续版本仅用于排序（compare 按数值全序），框架验证记录统一记当前基线。
seq 上限 MAX_SEQ，超出显式抛错（规范 §3 检查 6：不静默跨越基线）。
"""

import re

MAX_SEQ = 99999


class Adapter:
    PAT = re.compile(r"^(Beta|Release)(\d+)$")

    def resolve(self, v: str):
        m = self.PAT.match(v or "")
        if not m:
            return None
        n = int(m.group(2))
        if n < 1000:
            # 基线段从 1000 起（历史版本 beta1004 起）；小于 1000 非法
            return None
        return {
            "baseline": str(n),
            "channel": "dev" if m.group(1) == "Beta" else "release",
            "seq": n,
        }

    def validate(self, v: str) -> bool:
        return self.resolve(v) is not None

    def next(self, channel: str, cursor: dict) -> str:
        base = cursor["baseline"]
        try:
            b = int(base)
        except (TypeError, ValueError):
            raise ValueError(f"基线非法: {base!r}") from None
        if b < 1000:
            raise ValueError(f"基线须 >= 1000: {base!r}")
        key = "dev_seq" if channel == "dev" else "rel_seq"
        seq = cursor.get(key, 0) + 1
        if not isinstance(seq, int) or seq > MAX_SEQ:
            # 序号溢出必须显式抛错，不得静默跨越基线（规范 §3 检查 6）
            raise ValueError(f"{channel} 序号溢出(>{MAX_SEQ})，需 release 推进基线后继续")
        cursor[key] = seq
        if channel == "dev":
            return f"Beta{b + seq - 1}"
        dev_seq = cursor.get("dev_seq", 0)
        return f"Release{b + max(dev_seq, 1) - 1}"

    def bump(self, baseline: str, cursor=None) -> str:
        """发布成功后推进到下一段起点：已用包号 + 1；无游标时 baseline + 1。"""
        b = int(baseline)
        used = 0
        if isinstance(cursor, dict):
            try:
                used = max(int(cursor.get("dev_seq", 0)), 1) - 1
            except (TypeError, ValueError):
                used = 0
        return str(b + used + 1)

    def compare(self, a: str, b: str) -> int:
        ra, rb = self.resolve(a), self.resolve(b)
        if ra is None or rb is None:
            raise ValueError(f"无法比较: {a}, {b}")
        ka = (int(ra["baseline"]), 0 if ra["channel"] == "dev" else 1, ra["seq"])
        kb = (int(rb["baseline"]), 0 if rb["channel"] == "dev" else 1, rb["seq"])
        return (ka > kb) - (ka < kb)
