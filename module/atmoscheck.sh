#!/system/bin/sh
# 游戏杜比全景声自检，不用开游戏：
# 用 atmosprobe 按游戏杜比插件的参数建一个 5.1.2 播放器、放 3 秒静音，再看这段时间的系统日志，
# 判断游戏会不会给开全景声、声音有没有走到该走的地方，结果第一行写进 .runtime/atmoscheck.log。
# 开机稳定后由 service.sh 跑一次；“操作”页显示结果。
# 用法：atmoscheck.sh        跑一次
#       atmoscheck.sh status 输出上次结果的第一行
M=${0%/*}
. "$M/common.sh"
R="$M/.runtime"
mkdir -p "$R"
OUT="$R/atmoscheck.log"
if [ "$1" = status ]; then head -n 1 "$OUT" 2>/dev/null; exit 0; fi

# 结果：第一行是结论，后面是探针输出和相关日志，供排查
result() {
    { echo "$1"; echo "时间 $(date '+%m-%d %H:%M:%S')"; [ -z "$2" ] || echo "$2"; } > "$OUT.tmp" && mv -f "$OUT.tmp" "$OUT"
    echo "ATMOS_CHECK $1"
    exit 0
}
v=$(sed -n 's/^ATMOS_GAME=\([0-3]\).*/\1/p' "$M/config.conf" 2>/dev/null | tail -n 1)
[ -n "$v" ] || v=3
[ "$v" != 0 ] || result '跳过：设置为不改'
st=$(/system/bin/sh "$M/atmosgame.sh" status)
[ "${st##* }" = "$v" ] || result "没通过：开机时没换上系统库（$(grep ATMOS_GAME "$R/post-fs-data.log" 2>/dev/null | tail -n 1)）"
[ -x "$M/atmosprobe" ] || result '没通过：模块里缺少 atmosprobe'

t=$(date '+%m-%d %H:%M:%S.000')
probe=$("$BB" timeout -s KILL 15 "$M/atmosprobe" 3 2>&1)
log=$(logcat -d -T "$t" 2>/dev/null | grep -E 'create atmos channel|Do not support Atmos|isSupportAtmosGame|GAMEEXT, process type|DlbDapBufferAdapter: configure|DownmixBufferProvider|Created effect DAP_game' | cut -c1-220)
detail="$probe
$log"
has() { echo "$log" | grep -q "$1"; }
buf=$(echo "$probe" | sed -n 's/.*buffers=\([0-9]*\).*/\1/p')

case "$probe" in
    *'create=0 realize=0'*) ;;
    *)
        if [ "$v" = 3 ] && ! has 'Found effect'; then
            result '没通过：游戏会被拒——系统里找不到杜比游戏音效（DAP_game）。音效配置可能被别的音频模块覆盖，或游戏音效库没加载' "$detail"
        fi
        result '没通过：游戏会被拒——系统建不出 5.1.2 播放器' "$detail" ;;
esac
# 3 秒应放约 300 个 10 ms 的缓冲；远少于此说明音轨卡住
[ "${buf:-0}" -ge 200 ] || result "没通过：5.1.2 音轨卡住（3 秒只放了 ${buf:-0} 个缓冲，应约 300）" "$detail"
if [ "$v" = 3 ]; then
    has 'GAMEEXT, process type, -1' || result '没通过：游戏能开全景声，但 AudioFlinger 没交给杜比游戏音效' "$detail"
    has 'outChannelMask = 0x3' || result '没通过：杜比游戏音效没按 5.1.2 进、双声道出建起来' "$detail"
    result '通过：游戏能开全景声，5.1.2 由杜比游戏音效渲染成双声道' "$detail"
fi
result '通过：游戏能开全景声' "$detail"
