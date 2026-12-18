#!/usr/bin/env python3
"""把指定仓库的旧 Release 标记为「已废弃」并移除旧附件（用于模块 id 迁移后清理旧包）。

安全约束：必须显式传 --repo owner/name 与 --confirm；token 只从 devkit 读取，不打印。
用法: python3 tools/github_deprecate.py --repo owner/repo --confirm [--keep-tag beta1002]
"""
import argparse
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from github_publish import DEFAULT_TOKEN_FILE, deprecate_older_releases  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True, help="owner/repo")
    ap.add_argument("--keep-tag", default="", help="保留不处理的 Release tag")
    ap.add_argument("--confirm", action="store_true", help="确认执行远端修改")
    ap.add_argument("--token-file", default=os.environ.get("GITHUB_TOKEN_FILE", DEFAULT_TOKEN_FILE))
    args = ap.parse_args()
    if not args.confirm:
        sys.exit("拒绝执行：必须显式传入 --confirm")
    if not re.match(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", args.repo):
        sys.exit("--repo 格式应为 owner/repo")
    if not os.path.isfile(args.token_file):
        sys.exit(f"缺少 token 文件: {args.token_file}")
    token = open(args.token_file, encoding="utf-8").read().strip()
    if not token:
        sys.exit("token 为空")
    base = f"https://api.github.com/repos/{args.repo}"
    if not deprecate_older_releases(base, token, args.keep_tag):
        sys.exit("旧 Release 废弃处理未全部成功")


if __name__ == "__main__":
    main()
