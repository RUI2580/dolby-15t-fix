#!/system/bin/sh
# 开机最早阶段运行：全部检查通过才替换两个系统清单。
# 任何一步不对就什么都不做，手机按原系统启动。
P=${0%/*}
T=/dev/.mio_dolby
exec > "$P/early.log" 2>&1
tab=$(printf '\t')
boot=$(cat /proc/sys/kernel/random/boot_id)
rm -f "$P/bound" "$P/skip"
skip() { echo "SKIP $*"; echo "$*" > "$P/skip"; exit 0; }
block() { echo "BLOCK $*"; echo "$*" > "$P/blocked"; sync; echo "$*" > "$P/skip"; exit 0; }
sha() { set -- $(sha256sum "$1" 2>/dev/null); echo "$1"; }
label_of() { stat -c %C "$1" 2>/dev/null; }

# 充电、恢复、工厂模式不算一次开机，也不生效
mode=$(getprop ro.bootmode)
case "$mode" in
    charger*|recovery*|fastboot*|ftm*|factory*|meta*|silent*) skip "当前是特殊开机模式：$mode" ;;
esac

[ -e "$P/blocked" ] && skip "保护已触发：$(cat "$P/blocked")"
[ -r "$P/build.conf" ] || skip '缺少系统版本记录，请重新安装模块'
. "$P/build.conf"
[ "$(getprop ro.product.model)" = "$WANT_MODEL" ] || skip '机型不符'
[ "$(getprop ro.build.version.sdk)" = "$WANT_SDK" ] || skip '安卓版本不符'
[ "$(getprop ro.build.fingerprint)" = "$WANT_FINGERPRINT" ] || skip '系统已更新，请重新安装模块'

# 原清单和替换清单都要与记录一致
n=0
while IFS="$tab" read -r source target stock ours label; do
    [ -f "$target" ] && [ ! -L "$target" ] || skip "系统清单不存在：$target"
    [ "$(sha "$target")" = "$stock" ] || echo "WARN 系统清单与记录不同，模块将用自身清单替换：$target"
    [ "$(sha "$P/$source")" = "$ours" ] || skip "模块清单损坏：$source"
    n=$((n+1))
done < "$P/vintf.tsv"
[ "$n" = 2 ] || skip '清单记录不完整'

# 开机计数：started = 上次没开进系统；completed = 开进去了但没通过稳定检查
set -- $(cat "$P/boot_try" 2>/dev/null)
state=$1
count=$2
case "$count" in ''|*[!0-9]*) count=0 ;; esac
case "$state" in
    '') count=0 ;;
    completed) [ "$count" -lt 3 ] || block '连续 3 次开机没有通过稳定检查' ;;
    *) block '上次开机没有完成' ;;
esac
echo "started $((count+1))" > "$P/boot_try.tmp" && mv -f "$P/boot_try.tmp" "$P/boot_try" && sync
[ "$(cat "$P/boot_try" 2>/dev/null)" = "started $((count+1))" ] || skip '无法写入开机计数'

# 从这里开始，失败都要撤回，并把计数还原
undo() {
    while read -r done_target; do umount "$done_target"; done < "$P/bound.tmp"
    umount -l "$T" 2>/dev/null
    rmdir "$T" 2>/dev/null
    if [ "$count" = 0 ]; then rm -f "$P/boot_try"; else echo "completed $count" > "$P/boot_try"; fi
    sync
    skip "$*"
}
: > "$P/bound.tmp"
# 清单放在内存盘，避免系统给 /metadata 重新打标签时改掉它
mkdir "$T" || undo '无法创建内存目录'
mount -t tmpfs -o mode=0755,nosuid,nodev tmpfs "$T" || undo '无法创建内存盘'
n=0
while IFS="$tab" read -r source target stock ours label; do
    n=$((n+1))
    copy="$T/$n"
    cp "$P/$source" "$copy" && chown 0:0 "$copy" && chmod 0644 "$copy" && chcon "$label" "$copy" || undo "准备清单失败：$target"
    [ "$(sha "$copy")" = "$ours" ] && [ "$(label_of "$copy")" = "$label" ] || undo "清单副本不对：$target"
done < "$P/vintf.tsv"
mount -o remount,ro "$T" || echo 'WARN 内存盘未能改为只读'
n=0
while IFS="$tab" read -r source target stock ours label; do
    n=$((n+1))
    mount -o bind "$T/$n" "$target" || undo "替换失败：$target"
    echo "$target" >> "$P/bound.tmp"
    [ "$(sha "$target")" = "$ours" ] || undo "替换后内容不对：$target"
done < "$P/vintf.tsv"
echo "$boot" > "$P/bound.new" && mv -f "$P/bound.new" "$P/bound" && sync
[ "$(cat "$P/bound" 2>/dev/null)" = "$boot" ] || { rm -f "$P/bound"; undo '无法记录替换结果'; }
umount -l "$T"
rmdir "$T" 2>/dev/null
rm -f "$P/bound.tmp"
# 修 effect 配置标签：HAL 启动前把标签设对，否则 spatializer 库加载会因 SELinux 失败。
# 注意 early.sh 里没有 $M，模块根目录要自己算。
MDIR=/data/adb/modules/dolby_tinglan_15t
if [ -f "$P/files.tsv" ]; then
    while IFS="$tab" read -r source target size label; do
        case "$target" in /odm/etc/audio_effects_config.xml) ;; *) continue ;; esac
        [ -f "$MDIR/$source" ] || continue
        chcon "$label" "$MDIR/$source" 2>/dev/null && echo "CHCON_EARLY $target" || echo "CHCON_EARLY_FAIL $target"
    done < "$P/files.tsv"
fi

echo "ACTIVE $(cat /proc/uptime)"
