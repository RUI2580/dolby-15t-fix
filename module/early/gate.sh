#!/system/bin/sh
# NoMount 加载完之后、杜比服务启动之前运行。
# 清单已换但杜比文件没到位时，系统会一直等杜比解码服务，所以改为停用并自动重启一次。
# 文件都到位后，把两个清单的挂载换成 NoMount 规则，开机后不留挂载。
P=${0%/*}
ID=dolby_tinglan_15t
M=/data/adb/modules/$ID
exec > "$P/gate.log" 2>&1
tab=$(printf '\t')
boot=$(cat /proc/sys/kernel/random/boot_id)
sha() { set -- $(sha256sum "$1" 2>/dev/null); echo "$1"; }
why=
n=0
if [ "$(cat "$P/bound" 2>/dev/null)" != "$boot" ]; then
    # 没有完成记录，再看清单是不是换到一半被打断
    while IFS="$tab" read -r source target stock ours label; do
        [ "$(sha "$target")" != "$ours" ] || why='清单替换没有完整结束'
    done < "$P/vintf.tsv"
    [ -n "$why" ] || { echo 'INACTIVE 本次开机没有替换清单'; exit 0; }
elif [ ! -d "$M" ]; then why='模块目录不存在'
elif [ -e "$M/remove" ]; then why='模块正在卸载'
elif [ -e "$M/disable" ]; then why='模块已停用'
elif [ "$(cat "$M/.runtime/refuse.boot" 2>/dev/null)" = "$boot" ]; then
    why=$(cat "$M/.runtime/refuse")
    [ -n "$why" ] || why='NoMount 不可用'
else
    while IFS="$tab" read -r source target size label; do
        n=$((n+1))
        if [ ! -f "$target" ]; then why="NoMount 没有加载：$target"; break; fi
        if [ "$(stat -c %s "$target")" != "$size" ]; then why="文件大小不对：$target"; break; fi
        if [ "$(stat -c %C "$target")" != "$label" ]; then why="文件标签不对：$target"; break; fi
    done < "$P/files.tsv"
    [ -n "$why" ] || [ "$n" -gt 0 ] || why='文件清单为空'
fi
NM=/data/adb/modules/nomount/bin/nm
mounted() {
    while read -r a b c d point rest; do [ "$point" != "$1" ] || return 0; done < /proc/1/mountinfo
    return 1
}
good() { [ "$(sha "$1")" = "$ours" ] && [ "$(stat -c %C "$1")" = "$label" ]; }
# 顺序不能反：先加规则的话，原来的挂载就再也卸不掉了
swap() {
    real="$M/early/$source"
    chown 0:0 "$real" && chmod 0644 "$real" && chcon "$label" "$real" && good "$real" || {
        echo "KEPT_BIND 备用清单不对，保留挂载：$target"
        return
    }
    umount "$target" || umount -l "$target" || { echo "KEPT_BIND 卸不掉，保留挂载：$target"; return; }
    if timeout 3 "$NM" rule add "$target" "$real" && good "$target"; then
        if mounted "$target"; then echo "SWAPPED 还有残留挂载：$target"; else echo "SWAPPED $target"; fi
        return
    fi
    timeout 3 "$NM" rule del "$target"
    if mount -o bind "$real" "$target" && good "$target"; then
        echo "KEPT_BIND NoMount 规则没成功，改回挂载：$target"
    else
        why="清单换接失败：$target"
    fi
}
if [ -z "$why" ]; then
    echo "FILES_OK $n"
    while IFS="$tab" read -r source target stock ours label; do
        swap </dev/null
        [ -z "$why" ] || break
    done < "$P/vintf.tsv"
fi
if [ -n "$why" ]; then
    echo "FALLBACK $why"
    echo "$why" > "$P/blocked"
    sync
    # 只有确认停用标记写成功才重启，避免反复重启
    if [ -s "$P/blocked" ] && [ ! -e "$P/rebooted" ]; then
        : > "$P/rebooted"
        sync
        [ -e "$P/rebooted" ] && reboot
    fi
    exit 0
fi

# 只整理杜比数据目录的权限，不删除、不重建数据库
D=/data/vendor/dolby
prepare_data() {
    [ ! -L "$D" ] || { echo 'DATA 目录是链接，跳过'; return 1; }
    mkdir -p "$D" && [ "$(readlink -f "$D")" = "$D" ] || { echo 'DATA 目录异常，跳过'; return 1; }
    chown 1013:1013 "$D" && chmod 0770 "$D" && chcon u:object_r:vendor_data_file:s0 "$D" || return 1
    for name in dax_sqlite3.db dax_sqlite3.db-wal dax_sqlite3.db-shm dax_sqlite3.db-journal; do
        f="$D/$name"
        [ -e "$f" ] || [ -L "$f" ] || continue
        [ -f "$f" ] && [ ! -L "$f" ] && [ "$(stat -c %h "$f")" = 1 ] || { echo "DATA 跳过异常文件 $f"; continue; }
        chown 1013:1013 "$f" && chmod 0600 "$f" && chcon u:object_r:vendor_data_file:s0 "$f" || return 1
    done
}
if prepare_data; then echo DATA_OK; else echo DATA_FAILED; fi
echo "GATE_OK $(cat /proc/uptime)"
