"""工程版本适配器（规范 §3 / §3.1 连续编号模式，前缀版 Beta<N>/Release<N>）。

版本号每次 +1，连续递增（1001,1002,…），发正式版不跳千位、不回退；
正式版号 = 被发布包的实际编号（Beta<N> 包对应 Release<N> / tag vRelease<N> / zip beta<N>）。

CONTINUOUS = True（连续编号适配器，框架 §3.1）：
  baseline 存「已分配最大号」（十进制字符串，如 "3003"），来自 version-state/baseline.json；
  next(dev)：分配 baseline+1，并把 cursor["baseline"] 推进到新号（框架 dev 成功后写回 baseline.json）；
  next(release)：取 baseline 本身（最近 dev 包号），只推进 rel_seq；
  bump(baseline)：发布不再换基线，幂等返回 baseline（下一版 dev 自动 +1）；
  resolve：Beta<N> -> baseline=N-1（检查4：dev next 产出 Beta<base+1> 解析回 base）；
           Release<N> -> baseline=N（release next 产出 Release<base> 解析回 base）；
  compare：(baseline, 通道 dev<release, 序号) 全序，dev 版本严格递增；
  序号不设上限（基线即已用号）；大序号游标不改基线，满足检查6。
"""

import re


class Adapter:
    CONTINUOUS = True
    PAT = re.compile(r"^(Beta|Release)(\d+)$")

    def resolve(self, v: str):
        m = self.PAT.match(v or "")
        if not m:
            return None
        n = int(m.group(2))
        if n < 1000:
            # 历史版本自 1001 起；<1000 非法
            return None
        if m.group(1) == "Beta":
            return {"baseline": str(n - 1), "channel": "dev", "seq": n}
        return {"baseline": str(n), "channel": "release", "seq": n}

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
        if channel == "dev":
            n = b + 1
            cursor["baseline"] = str(n)
            cursor["dev_seq"] = 0
            return f"Beta{n}"
        cursor["rel_seq"] = cursor.get("rel_seq", 0) + 1
        return f"Release{b}"

    def bump(self, baseline: str, cursor=None) -> str:
        """发布成功后不推进基线（连续编号）；下个 dev 自动 baseline+1。"""
        return str(baseline)

    def compare(self, a: str, b: str) -> int:
        ra, rb = self.resolve(a), self.resolve(b)
        if ra is None or rb is None:
            raise ValueError(f"无法比较: {a}, {b}")
        ka = (int(ra["baseline"]), 0 if ra["channel"] == "dev" else 1, ra["seq"])
        kb = (int(rb["baseline"]), 0 if rb["channel"] == "dev" else 1, rb["seq"])
        return (ka > kb) - (ka < kb)
