"""工程版本适配器（规范 §3 v0.3.1，前缀版 Beta<N>/Release<N>）。

框架版本（FRAMEWORK_VERSION）：
  dev     -> Beta<N>      例：Beta1005
  release -> Release<N>   例：Release1005
解析结果：baseline = N // 1000（整数基线组，字符串），channel = dev/release，seq = N。
游标由框架注入 {"baseline": "<B>", "dev_seq": n, "rel_seq": m}；seq 为基线组内序号
（1..999），N = B*1000 + seq。序号达到 1000 必须显式抛错，由 release 推进基线后继续。
bump(baseline) 返回下一基线组（B+1），发布成功后框架调用并把两通道序号归零。
compare 为全序：基线 → 通道（dev < release）→ 序号。
"""

import re


class Adapter:
    PAT = re.compile(r"^(Beta|Release)(\d+)$")

    def resolve(self, v: str):
        m = self.PAT.match(v or "")
        if not m:
            return None
        prefix, n = m.group(1), int(m.group(2))
        if n < 1000:
            # 基线组从 1 开始（历史版本 beta1004 起）；0 组非法
            return None
        return {
            "baseline": str(n // 1000),
            "channel": "dev" if prefix == "Beta" else "release",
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
        if b < 1:
            raise ValueError(f"基线须 >= 1: {base!r}")
        prefix = "Beta" if channel == "dev" else "Release"
        key = "dev_seq" if channel == "dev" else "rel_seq"
        seq = cursor.get(key, 0) + 1
        if not isinstance(seq, int) or seq >= 1000:
            # 序号溢出必须显式抛错，不得静默跨越基线（规范 §3 检查 6）
            raise ValueError(f"{channel} 序号溢出(>=1000)，需 release 推进基线后继续")
        cursor[key] = seq
        return f"{prefix}{b * 1000 + seq}"

    def bump(self, baseline: str) -> str:
        return str(int(baseline) + 1)

    def compare(self, a: str, b: str) -> int:
        ra, rb = self.resolve(a), self.resolve(b)
        if ra is None or rb is None:
            raise ValueError(f"无法比较: {a}, {b}")
        ka = (int(ra["baseline"]), 0 if ra["channel"] == "dev" else 1, ra["seq"])
        kb = (int(rb["baseline"]), 0 if rb["channel"] == "dev" else 1, rb["seq"])
        return (ka > kb) - (ka < kb)
