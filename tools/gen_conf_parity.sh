#!/usr/bin/env bash
# 生成 crates/dolby_module/tests/data/conf_parity.txt 黄金对拍夹具。
# 关键语义直接从 module/common.sh 的 conf/conf_tune 与 module/action.sh 的只读配置分支取，
# 不另写一份 shell 逻辑；getprop 用空返回桩，模拟无设备运行态。
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/crates/dolby_module/tests/data/conf_parity.txt"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

getprop() { :; }
export -f getprop
M="$TMP"
R=""
export M R
# shellcheck disable=SC1091
source "$ROOT/module/common.sh"

BRANCHES="$(sed -n '34p;35p;36,47p;48,60p;71,73p;84p' "$ROOT/module/action.sh")"
KEYS=(FREEZE_OPLUS FIX_AC3 FIX_SPAT AC4_MC AC4_IMS AC4_TUNE HRIR ATMOS_GAME AUDIO_INFO SAVE_LOG)
TUNE_KEYS=(AC4_TUNE HRIR)

mkdir -p "$(dirname "$OUT")"
: > "$OUT"

emit_case() {
    local name="$1" cfg="$2"
    printf '%s\n' "$cfg" > "$M/config.conf"
    {
        echo "=== CASE $name"
        echo "CONF_TEXT"
        cat "$M/config.conf"
        echo "END_CONF"
        for k in "${KEYS[@]}"; do
            echo "CONF $k $(conf "$k")"
        done
        for k in "${TUNE_KEYS[@]}"; do
            echo "TUNE $k $(conf_tune "$k")"
        done
        while IFS= read -r line; do
            echo "STATUS $line"
        done < <(eval "$BRANCHES")
    } >> "$OUT"
}

emit_case "default" "$(cat "$ROOT/module/config.conf")"
emit_case "missing_and_empty" "# 缺键与空值
FREEZE_OPLUS=
FIX_SPAT=1
HRIR=3
ATMOS_GAME=2
"
emit_case "invalid_and_last_wins" "# HRIR=1
HRIR=2abc
HRIR=9
AC4_TUNE=3x
FIX_AC3=1
FREEZE_OPLUS=1
FREEZE_OPLUS=0
SAVE_LOG=0
AUDIO_INFO=1
AUDIO_INFO=
"
emit_case "reordered_and_whitespace" "# 乱序、空格、大小写
  FIX_SPAT=1
HRIR= 2
HRIR=1
SAVE_LOG=0 # 行尾注释
AUDIO_INFO=0
ATMOS_GAME=1
FREEZE_OPLUS=1
"
echo "generated: $OUT ($(wc -l < "$OUT") lines)"
