#!/usr/bin/env bash
# @behavior: package
# @requires: bump-version
# @reads: version-meta, version-sources, build-output
# @writes: package
# @side-effect: no
# @idempotent: yes
# 打包：产物落入工程内 build/（规范 §4 构建产物目录、§2 产物清单须相对工程根），
# 记录哈希/字节数/提交前 HEAD，并输出 artifacts 供框架聚合验证记录。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
SRC=$(sh "$PROJECT_ROOT/tools/package.sh" 2>/dev/null | tail -n 1)
[ -f "$SRC" ] || die "打包产物缺失" 20
REL="build/$(basename "$SRC")"
mkdir -p "$FRAMEWORK_PROJECT/build"
cp -f "$SRC" "$FRAMEWORK_PROJECT/$REL" || die "复制产物到工程 build/ 失败" 20
ZIP="$FRAMEWORK_PROJECT/$REL"
SHA=$(sha256sum "$ZIP" | cut -d' ' -f1)
manifest_set zip_rel "$REL"
manifest_set zip_sha256 "$SHA"
manifest_set zip_bytes "$(wc -c < "$ZIP" | tr -d ' ')"
[ -n "$(manifest_get head_before)" ] || manifest_set head_before "$(git -C "$PROJECT_ROOT" rev-parse HEAD)"
emit "{\"zip\":\"$REL\",\"sha256\":\"$SHA\",\"artifacts\":{\"$REL\":\"$SHA\"}}"
