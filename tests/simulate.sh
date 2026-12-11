#!/bin/bash
# 在电脑上模拟开机，验证保护逻辑。不连手机。用法：bash tests/simulate.sh
# 在 Windows 上会自动转到 WSL 里跑，快很多；想留在 Git Bash 里跑：NO_WSL=1 bash tests/simulate.sh
HERE=$(cd "$(dirname "$0")/.." && pwd)
if [ -n "$MSYSTEM" ] && [ -z "$NO_WSL" ] && MSYS_NO_PATHCONV=1 wsl.exe -e test -x /usr/bin/unzip 2>/dev/null; then
  MSYS_NO_PATHCONV=1 exec wsl.exe -e bash -c 'exec bash "$0" 2>&1' "/mnt$HERE/tests/simulate.sh"
fi
SECONDS=0
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
ZIP=$(ls -t "$HERE"/dist/*.zip | head -1)
echo "测试 ${ZIP##*/}"
pass=0
fail=0
mkdir -p "$W/bin"
cat > "$W/bin/getprop" <<'E'
#!/bin/bash
sed -n "s|^$1=||p" "$ROOT/props" | head -1
E
cat > "$W/bin/chcon" <<'E'
#!/bin/bash
[ -e "$ROOT/fail_chcon" ] && exit 1
echo "$2|$1" >> "$ROOT/labels"
E
cat > "$W/bin/stat" <<'E'
#!/bin/bash
if [ "$1 $2" = "-c %C" ]; then
  awk -F'|' -v p="$3" '$1==p{l=$2} END{print l}' "$ROOT/labels"
  exit
fi
exec /usr/bin/stat "$@"
E
cat > "$W/bin/mount" <<'E'
#!/bin/bash
if [ "$2" = bind ]; then
  c=$(cat "$ROOT/bindcount" 2>/dev/null || echo 0)
  c=$((c+1))
  echo $c > "$ROOT/bindcount"
  [ "$(cat "$ROOT/fail_bind" 2>/dev/null)" = $c ] && exit 1
  cp "$4" "$4.stock"
  cat "$3" > "$4"
  echo "$4|$(stat -c %C "$3")" >> "$ROOT/labels"
  echo "1 2 0:1 / $4 rw" >> "$ROOT/proc/1/mountinfo"
fi
exit 0
E
cat > "$W/bin/umount" <<'E'
#!/bin/bash
[ "$1" = -l ] && lazy=1 && shift
if [ -d "$1" ]; then rm -rf "$1"; mkdir -p "$1"; exit 0; fi
[ -e "$ROOT/fail_umount" ] && exit 1
if [ -f "$1.stock" ]; then
  cat "$1.stock" > "$1"; rm -f "$1.stock"
  grep -vF " $1 " "$ROOT/proc/1/mountinfo" > "$ROOT/mi"; cat "$ROOT/mi" > "$ROOT/proc/1/mountinfo"
fi
E
cat > "$W/nm" <<'E'
#!/bin/bash
[ -e "$ROOT/fail_nm" ] && [ "$1" = rule ] && exit 1
case "$1 $2" in
  'rule add')
    # 真机上先加规则会让原来的挂载再也卸不掉
    grep -qF " $3 " "$ROOT/proc/1/mountinfo" && echo "$3" >> "$ROOT/orphans"
    cp "$3" "$3.nmorig"
    if [ -e "$ROOT/nm_wrong" ]; then echo wrong > "$3"; else cat "$4" > "$3"; fi
    echo "$3|$(stat -c %C "$4")" >> "$ROOT/labels"
    ;;
  'rule del') [ ! -f "$3.nmorig" ] || { cat "$3.nmorig" > "$3"; rm -f "$3.nmorig"; } ;;
esac
exit 0
E
cat > "$W/busybox" <<'E'
#!/bin/bash
case "$1" in
  timeout) shift; while [ "${1#-}" != "$1" ]; do shift 2; done; shift; exec "$@" ;;
  *) exec "$@" ;;
esac
E
cat > "$W/bin/pm" <<'E'
#!/bin/bash
[ -e "$ROOT/fail_pm" ] && exit 1
echo "$*" >> "$ROOT/pmlog"
state=$(cat "$ROOT/center")
case "$1" in
  path)
    case "${@: -1}" in
      android) echo package:/system/framework/framework-res.apk ;;
      org.lunaris.dolby) [ -f "$ROOT/app" ] && echo "package:$(cat "$ROOT/app")" ;;
    esac ;;
  list)
    case " $* " in *' -d '*) want=disabled ;; *' -e '*) want=enabled ;; *) want=$state ;; esac
    [ "$state" = absent ] || [ "$state" != "$want" ] || echo package:com.oplus.audio.effectcenter ;;
  disable-user) [ -e "$ROOT/fail_disable" ] && exit 1; echo disabled > "$ROOT/center" ;;
  enable) echo enabled > "$ROOT/center" ;;
  uninstall) rm -f "$ROOT/app" ;;
esac
E
cat > "$W/bin/readlink" <<'E'
#!/bin/bash
case "$2" in */data/adb/metamodule) cat "$ROOT/metamodule" ;; *) echo "$2" ;; esac
E
for c in chown chmod sync sleep; do printf '#!/bin/bash\nexit 0\n' > "$W/bin/$c"; done
cat > "$W/bin/setprop" <<'E'
#!/bin/bash
echo "$*" >> "$ROOT/setprops"
sed -i "/^$1=/d" "$ROOT/props"
case "$1" in ctl.*) ;; *) echo "$1=$2" >> "$ROOT/props" ;; esac
E
cat > "$W/bin/dumpsys" <<'E'
#!/bin/bash
cat "$ROOT/dump.$1" 2>/dev/null
E
cat > "$W/bin/logcat" <<'E'
#!/bin/bash
echo "$*" >> "$ROOT/logcat.args"
case " $* " in *' OplusSpatEffect_AIDL:D '*) # 空间音频日志：放完一遍就结束
  if [ -e "$ROOT/spat.txt" ]; then
    mv "$ROOT/spat.txt" "$ROOT/spat.done"
    while IFS= read -r l; do
      case "$l" in WAIT*) /usr/bin/sleep "${l#WAIT}" ;; *) echo "$l" ;; esac
    done < "$ROOT/spat.done"
  fi
  exit ;;
esac
case " $* " in *' -d '*)
  echo '12-03 00:34:28.1 1 1 D CCodec  : allocate(c2.dolby.ac4.decoder)'
  echo '12-03 00:34:28.2 1 1 D CCodec  : Notification abc' ;;
esac
E
cat > "$W/bin/dmesg" <<'E'
#!/bin/bash
echo "[ 1.0] init: Service 'mio-dolby-codec' (pid 1) received SIGBUS"
echo "[ 1.1] init: Service 'media' (pid 5) received signal 9"
echo "[ 1.2] init: Service 'mediadrm' (pid 6) exited"
E
cat > "$W/bin/reboot" <<'E'
#!/bin/bash
echo reboot >> "$ROOT/reboots"
E
/usr/bin/chmod +x "$W"/bin/* "$W/nm" "$W/busybox"
export PATH="$W/bin:$PATH"

TPL="$W/tpl"
mkdir -p "$TPL"
unzip -qo "$ZIP" -d "$TPL"
rm -rf "$TPL/system"
MAN1=system_ext/etc/vintf/manifest.xml
MAN2=vendor/etc/vintf/manifest/android.hardware.drm-service.clearkey.xml
h() { sha256sum < "$1" | cut -d' ' -f1; }
no=0
new() { # 一台刚装好模块的手机
  no=$((no+1))
  export ROOT="$W/r$no"
  D="$ROOT/data/adb/modules/dolby_pjz110_fix"
  P="$ROOT/metadata/vold/ksu/dolby_pjz110_fix"
  NM="$ROOT/data/adb/modules/nomount"
  mkdir -p "$D" "$P" "$ROOT/dev" "$ROOT/proc/1" "$ROOT/data/adb/ksu/bin" "$ROOT/odm/etc" "$ROOT/proc/sys/kernel/random" "$ROOT/data/vendor" "$ROOT/data/adb/nomount" "$NM/bin" "$ROOT/system_ext/etc/vintf" "$ROOT/vendor/etc/vintf/manifest"
  cp -R "$TPL/." "$D/"
  for f in "$D"/*.sh "$D"/early/*.sh; do
    sed -i -E "s#/(data|metadata|proc)/#$ROOT/\1/#g; s#=/dev/\.#=$ROOT/dev/.#; s#/system/bin/sh #bash #g; s#/odm/etc/#$ROOT/odm/etc/#g; s#-d /metadata ]#-d $ROOT/metadata ]#; s#/system_ext/lib64/libopl#$ROOT/system_ext/lib64/libopl#g; s#/system/lib64/libmediaplayer#$ROOT/system/lib64/libmediaplayer#g" "$f"
  done
  : > "$ROOT/proc/1/mountinfo"
  : > "$ROOT/labels"
  echo enabled > "$ROOT/center"
  echo /system_ext/priv-app/LunarisDolby.apk > "$ROOT/app"
  cp "$W/busybox" "$ROOT/data/adb/ksu/bin/busybox"
  head -n 8 "$D/files.tsv" > "$D/f.n" && mv "$D/f.n" "$D/files.tsv" # 只留几条，加快测试
  for f in "$D/early/vintf.tsv" "$D/files.tsv"; do
    awk -F'\t' -v OFS='\t' -v r="$ROOT" '{$2=r $2} 1' "$f" > "$f.n"
    mv "$f.n" "$f"
  done
  echo stock1 > "$ROOT/$MAN1"
  echo stock2 > "$ROOT/$MAN2"
  awk -F'\t' -v OFS='\t' -v a="$(h "$ROOT/$MAN1")" -v b="$(h "$ROOT/$MAN2")" 'NR==1{$3=a} NR==2{$3=b} 1' "$D/early/vintf.tsv" > "$D/v"
  mv "$D/v" "$D/early/vintf.tsv"
  cp -R "$D/early/." "$P/"
  cp "$D/files.tsv" "$P/"
  echo "$P" > "$D/preinit-path"
  # 沙盒里的早期目录路径更长，让 preinit_dir 直接返回它
  printf 'preinit_dir() { echo "%s"; }\n' "$P" >> "$D/common.sh"
  touch "$D/skip_mount"
  printf 'WANT_MODEL=PJZ110\nWANT_SDK=37\nWANT_FINGERPRINT=fp1\n' > "$P/build.conf"
  printf 'ro.bootmode=reboot\nro.product.model=PJZ110\nro.build.version.sdk=37\nro.build.fingerprint=fp1\n' > "$ROOT/props"
  echo versionCode=785 > "$NM/module.prop"
  cp "$W/nm" "$NM/bin/nm"
  echo "$NM" > "$ROOT/metamodule"
}
start_boot() { # 重启后，内存里的替换和 NoMount 规则都会消失
  no=$((no+1))
  echo "boot$no" > "$ROOT/proc/sys/kernel/random/boot_id"
  echo 1.0 > "$ROOT/proc/uptime"
  rm -rf "$ROOT/dev/.mio_dolby" "$ROOT/bindcount" "$ROOT/reboots" "$ROOT/vendor/lib64" "$ROOT/system_ext/lib64" "$ROOT/vendor/bin" "$ROOT/system_ext/bin"
  for m in "$ROOT/$MAN1" "$ROOT/$MAN2"; do
    for x in stock nmorig; do [ ! -f "$m.$x" ] || { cat "$m.$x" > "$m"; rm -f "$m.$x"; }; done
  done
  : > "$ROOT/proc/1/mountinfo"
  : > "$ROOT/labels"
}
early() { bash "$P/early.sh"; }
pfd() { bash "$D/post-fs-data.sh"; }
gate() { bash "$P/gate.sh"; }
inject() { # 模拟 NoMount 加载
  [ -e "$D/skip_mount" ] && return
  while IFS=$'\t' read -r s t n l; do
    mkdir -p "${t%/*}"
    truncate -s "$n" "$t"
    echo "$t|$l" >> "$ROOT/labels"
  done < "$D/files.tsv"
}
bound() { [ "$(cat "$P/bound" 2>/dev/null)" = "$(cat "$ROOT/proc/sys/kernel/random/boot_id")" ]; }
mounts() { wc -l < "$ROOT/proc/1/mountinfo"; }
ours() { for i in 1 2; do [ "$(h "$(sed -n ${i}p "$P/vintf.tsv" | cut -f2)")" = "$(sed -n ${i}p "$P/vintf.tsv" | cut -f4)" ] || return 1; done; }
stock() { [ "$(cat "$ROOT/$MAN1")" = stock1 ] && [ "$(cat "$ROOT/$MAN2")" = stock2 ]; }
ok() {
  if eval "$2"; then
    pass=$((pass+1)); echo "通过  $1"
  else
    fail=$((fail+1)); echo "失败  $1   [$2]"
    tail -n 3 "$P"/*.log "$D"/.runtime/*.log 2>/dev/null | sed 's/^/        /'
  fi
}
good_service() {
  mkdir -p "$ROOT/proc/77"
  echo "77 (x y) S 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1671 0" > "$ROOT/proc/77/stat"
  for s in vendor.audio-hal-aidl audioserver; do
    printf 'init.svc_debug_pid.%s=77\nro.boottime.%s=16715137181\n' "$s" "$s" >> "$ROOT/props"
  done
  printf 'sys.boot_completed=1\ninit.svc.mio-dolby-codec=running\ninit.svc_debug_pid.mio-dolby-codec=88\n' >> "$ROOT/props"
  printf '%s\n' 'echo run >> "$ROOT/installs"' '[ -e "$ROOT/fail_install" ] && exit 1' 'echo "$ROOT/data/app/x/base.apk" > "$ROOT/app"' > "$D/install-app.sh"
}

new; start_boot; early; pfd; inject; gate
ok '正常开机：清单已替换' 'bound && ! stock'
ok '正常开机：允许加载文件' '[ ! -e "$D/skip_mount" ]'
ok '正常开机：启动前检查通过' 'grep -q GATE_OK "$P/gate.log" && [ ! -e "$ROOT/reboots" ]'
ok '清单换接：内容是替换版，没有残留挂载' 'ours && [ "$(mounts)" = 0 ] && [ "$(grep -c "^SWAPPED" "$P/gate.log")" = 2 ]'
ok '清单换接：先卸挂载再加规则' '[ ! -e "$ROOT/orphans" ]'
ok '正常开机：内存目录已清理' '[ ! -e "$ROOT/dev/.mio_dolby" ]'
good_service; bash "$D/service.sh"
ok '正常开机：判定稳定并清零计数' 'grep -q STABLE "$D/.runtime/service.log" && [ ! -e "$P/boot_try" ] && [ ! -e "$P/blocked" ]'
ok '正常开机：状态写进模块说明' 'grep -qF "description=[已生效]" "$D/module.prop"'
ok '正常开机：打开 AC4 的 7.1.4 开关' 'grep -qx "debug.mio.dolby.ac4mc 12" "$ROOT/setprops" && grep -qx "AC4_MC 12" "$D/.runtime/service.log"'
ok '正常开机：AC4 IMS 默认原样双声道并开 2 档调音' 'grep -qx "debug.mio.dolby.ac4ims 0" "$ROOT/setprops" && grep -qx "debug.mio.dolby.ac4tune 2" "$ROOT/setprops" && grep -qx "AC4_TUNE 2" "$D/.runtime/service.log"'
ok '默认：不停用音效中心' '[ "$(cat "$ROOT/center")" = enabled ] && ! grep -q disable-user "$ROOT/pmlog"'
ok 'App：稳定后安装并记账' '[ "$(wc -l < "$ROOT/installs")" = 1 ] && [ -e "$D/.runtime/app-installed-by-module" ]'
start_boot; early; pfd; inject; gate; bash "$D/service.sh"
ok '第二次开机：同样正常，记账还在' 'ours && [ "$(mounts)" = 0 ] && grep -q STABLE "$D/.runtime/service.log" && [ -e "$D/.runtime/app-installed-by-module" ]'

new; start_boot; early; start_boot; early; pfd
ok '上次卡住：这次不替换' 'stock && ! bound && [ -e "$P/blocked" ]'
ok '上次卡住：这次不加载文件' '[ -e "$D/skip_mount" ]'
start_boot; early
ok '上次卡住：之后也保持停用' 'stock && ! bound'

new
for i in 1 2 3; do start_boot; early; echo "completed $(cut -d' ' -f2 "$P/boot_try")" > "$P/boot_try"; done
ok '开机后马上重启 3 次以内：不误停用' 'bound && [ ! -e "$P/blocked" ]'
start_boot; early
ok '连续 3 次没通过稳定检查：停用' 'stock && [ -e "$P/blocked" ]'

new; sed -i 's/fp1/fp2/' "$ROOT/props"; start_boot; early; pfd
ok '系统更新：不生效、不计数' 'stock && [ -e "$D/skip_mount" ] && [ ! -e "$P/boot_try" ] && [ ! -e "$P/blocked" ]'
new; sed -i 's/PJZ110/PHB110/' "$ROOT/props"; start_boot; early
ok '机型不符：不生效' 'stock && ! bound'
new; sed -i 's/ro.bootmode=.*/ro.bootmode=charger/' "$ROOT/props"; start_boot; early
ok '关机充电：不生效、不计数' 'stock && [ ! -e "$P/boot_try" ]'
new; echo changed > "$ROOT/$MAN2"; start_boot; early
ok '系统清单变了：不替换' '! bound && [ "$(cat "$ROOT/$MAN1")" = stock1 ]'
new; echo x >> "$P/vintf/clearkey.xml"; start_boot; early
ok '模块清单损坏：不替换' 'stock && ! bound'
new; echo 2 > "$ROOT/fail_bind"; start_boot; early
ok '第二个清单替换失败：全部撤回' 'stock && ! bound && [ ! -e "$P/boot_try" ]'
new; touch "$ROOT/fail_chcon"; start_boot; early
ok '标签设置失败：不替换' 'stock && ! bound'
new; rm -f "$P/build.conf"; start_boot; early
ok '缺少版本记录：不替换' 'stock && ! bound'

for c in 已停用 待卸载 自身保护触发 版本过低 驱动无响应 换了元模块; do
  new
  case $c in
    已停用) touch "$NM/disable" ;;
    待卸载) touch "$NM/remove" ;;
    自身保护触发) touch "$ROOT/data/adb/nomount/disable" ;;
    版本过低) echo versionCode=720 > "$NM/module.prop" ;;
    驱动无响应) printf '#!/bin/bash\nexit 1\n' > "$NM/bin/nm" ;;
    换了元模块) echo /x > "$ROOT/metamodule" ;;
  esac
  start_boot; early; pfd; inject; gate
  ok "NoMount $c：停用并只重启一次" '[ -e "$P/blocked" ] && [ "$(wc -l < "$ROOT/reboots")" = 1 ] && [ -e "$D/skip_mount" ]'
  start_boot; early; pfd; inject; gate
  ok "NoMount $c：重启后是原系统，不再重启" 'stock && ! bound && [ ! -e "$ROOT/reboots" ]'
done
new; start_boot; early; pfd; gate
ok 'NoMount 没加载出文件：停用并重启一次' '[ -e "$P/blocked" ] && [ -e "$ROOT/reboots" ]'
new; start_boot; early; pfd; inject; echo "$(sed -n 5p "$P/files.tsv" | cut -f2)|u:object_r:wrong:s0" >> "$ROOT/labels"; gate
ok '文件标签不对：停用并重启' 'grep -q 标签不对 "$P/blocked" && [ -e "$ROOT/reboots" ]'
new; start_boot; early; touch "$D/disable"; gate
ok '安全模式停用了模块：重启一次' '[ -e "$ROOT/reboots" ]'
new; start_boot; early; rm -f "$P/bound"; pfd; gate
ok '清单换到一半被打断：能发现并重启' '[ -e "$ROOT/reboots" ] && grep -q 没有完整结束 "$P/blocked"'
new; start_boot; gate
ok '没替换清单：启动前检查不做任何事' '[ ! -e "$ROOT/reboots" ] && [ ! -e "$P/blocked" ]'

svc() { new; start_boot; early; pfd; inject; gate; good_service; }
svc; sed -i 's/ 1671 0/ 9000 0/' "$ROOT/proc/77/stat"; bash "$D/service.sh"
ok '音频服务重启过：下次停用' 'grep -q 重启过 "$P/blocked"'
svc; sed -i 's/codec=running/codec=restarting/' "$ROOT/props"; bash "$D/service.sh"
ok '解码服务没运行：下次停用' 'grep -q 没有运行 "$P/blocked"'
svc; sed -i '/svc_debug_pid.audioserver/d' "$ROOT/props"; bash "$D/service.sh"
ok '音频服务不在：下次停用' '[ -e "$P/blocked" ]'
new; start_boot; echo sys.boot_completed=1 >> "$ROOT/props"; echo 测试 > "$P/skip"; bash "$D/service.sh"
ok '未生效时：只更新说明，不动应用' 'grep -qF "未生效：测试" "$D/module.prop" && [ ! -e "$ROOT/pmlog" ] && [ ! -e "$ROOT/installs" ]'
svc; echo stock1 > "$ROOT/$MAN1"; bash "$D/service.sh"
ok '清单中途变回原样：下次停用' 'grep -q 没有保持替换 "$P/blocked"'
ok '不稳定时：不装 App、不动音效中心' '[ ! -e "$ROOT/installs" ] && [ ! -e "$ROOT/pmlog" ]'

# 清单换接
new; start_boot; early; pfd; inject; touch "$ROOT/fail_nm"; gate
ok '规则加不上：改回挂载，照常可用' 'ours && [ "$(mounts)" = 2 ] && grep -q GATE_OK "$P/gate.log" && [ ! -e "$P/blocked" ]'
good_service; bash "$D/service.sh"
ok '规则加不上：稳定检查也能通过' 'grep -q STABLE "$D/.runtime/service.log"'
new; start_boot; early; pfd; inject; touch "$ROOT/nm_wrong"; gate
ok '规则内容不对：撤掉规则，改回挂载' 'ours && [ "$(mounts)" = 2 ] && [ ! -e "$P/blocked" ]'
new; start_boot; early; pfd; inject; touch "$ROOT/fail_umount"; gate
ok '挂载卸不掉：保留挂载，不加规则' 'ours && [ "$(mounts)" = 2 ] && [ ! -e "$ROOT/orphans" ] && grep -q GATE_OK "$P/gate.log"'
new; start_boot; early; pfd; inject; echo x >> "$D/early/vintf/clearkey.xml"; gate
ok '备用清单损坏：只保留那一个挂载' 'ours && [ "$(mounts)" = 1 ] && grep -q GATE_OK "$P/gate.log"'
new; start_boot; early; pfd; inject; touch "$ROOT/fail_nm"; echo 3 > "$ROOT/fail_bind"; gate
ok '规则和挂载都失败：停用并重启一次' 'grep -q 换接失败 "$P/blocked" && [ "$(wc -l < "$ROOT/reboots")" = 1 ]'
start_boot; early; pfd; inject; gate
ok '规则和挂载都失败：重启后是原系统' 'stock && ! bound && [ ! -e "$ROOT/reboots" ]'

# 音效中心
S1="audioeffectcenter-disabled-by-module"
svc; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1\r/' "$D/config.conf"; bash "$D/service.sh"
ok '设为停用：稳定后停用并记账' '[ "$(cat "$ROOT/center")" = disabled ] && [ -e "$D/.runtime/$S1" ]'
sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=0/' "$D/config.conf"; start_boot; early; pfd; inject; gate; bash "$D/service.sh"
ok '改回不停用：自动恢复' '[ "$(cat "$ROOT/center")" = enabled ] && [ ! -e "$D/.runtime/$S1" ]'
svc; echo disabled > "$ROOT/center"; bash "$D/service.sh"
ok '你自己停用的：默认不去动它' '[ "$(cat "$ROOT/center")" = disabled ]'
svc; echo disabled > "$ROOT/center"; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/' "$D/config.conf"; bash "$D/service.sh"
ok '你自己停用的：不记到模块名下' '[ ! -e "$D/.runtime/$S1" ]'
svc; touch "$ROOT/fail_disable"; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/' "$D/config.conf"; bash "$D/service.sh"
ok '停用失败：不记账' '[ ! -e "$D/.runtime/$S1" ]'
svc; echo absent > "$ROOT/center"; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/' "$D/config.conf"; bash "$D/service.sh"
ok '没有音效中心：跳过' '[ ! -e "$D/.runtime/$S1" ] && grep -q STABLE "$D/.runtime/service.log"'
svc; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/' "$D/config.conf"; bash "$D/service.sh"; echo 测试 > "$P/blocked"; start_boot; early; pfd; bash "$D/service.sh"
ok '保护触发后：恢复音效中心' '[ "$(cat "$ROOT/center")" = enabled ] && [ ! -e "$D/.runtime/$S1" ]'

# AC4 的 7.1.4 开关
svc; sed -i 's/^AC4_MC=.*/AC4_MC=0/' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4：设为 0 就不打开' '! grep -q debug.mio.dolby.ac4 "$ROOT/setprops" && grep -q STABLE "$D/.runtime/service.log"'
svc; sed -i 's/^AC4_IMS=.*/AC4_IMS=1/' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4_IMS：设为 1 时 IMS 交空间音频，7.1.4 与调音照开' 'grep -qx "debug.mio.dolby.ac4ims 1" "$ROOT/setprops" && grep -qx "debug.mio.dolby.ac4mc 12" "$ROOT/setprops" && grep -qx "AC4_IMS 1" "$D/.runtime/service.log"'
svc; sed -i '/^AC4_IMS=/d; /^AC4_TUNE=/d' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4_IMS/TUNE：设置里没有这两项按默认（IMS=0、TUNE=2）' 'grep -qx "debug.mio.dolby.ac4ims 0" "$ROOT/setprops" && grep -qx "debug.mio.dolby.ac4tune 2" "$ROOT/setprops"'
svc; sed -i 's/^AC4_TUNE=.*/AC4_TUNE=0/' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4_TUNE：设为 0 时关闭调音' 'grep -qx "debug.mio.dolby.ac4tune 0" "$ROOT/setprops" && grep -qx "AC4_TUNE 0" "$D/.runtime/service.log"'
svc; sed -i 's/^AC4_TUNE=.*/AC4_TUNE=3/' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4_TUNE：设为 3 时开启 3 档调音' 'grep -qx "debug.mio.dolby.ac4tune 3" "$ROOT/setprops" && grep -qx "AC4_TUNE 3" "$D/.runtime/service.log"'
svc; sed -i 's/^FIX_SPAT=.*/FIX_SPAT=0/' "$D/config.conf"; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4：不配合空间音频时不打开' '! grep -q debug.mio.dolby.ac4 "$ROOT/setprops"'
new; sed -i 's/fp1/fp2/' "$ROOT/props"; start_boot; early; pfd; good_service; : > "$ROOT/setprops"; bash "$D/service.sh"
ok 'AC4：模块本次没生效就不打开' '! grep -q debug.mio.dolby.ac4 "$ROOT/setprops" && grep -q INACTIVE "$D/.runtime/service.log"'
svc; : > "$ROOT/setprops"; bash "$D/post-fs-data.sh"
ok 'AC4：post-fs-data 阶段不用 setprop（会卡开机）' '! grep -q . "$ROOT/setprops" && ! grep -q setprop "$D/post-fs-data.sh"'

# 杜比 App 与卸载
svc; echo "$ROOT/data/app/mine/base.apk" > "$ROOT/app"; bash "$D/service.sh"
ok 'App：你原来装的不记到模块名下' '[ ! -e "$D/.runtime/app-installed-by-module" ]'
svc; touch "$ROOT/fail_install"; bash "$D/service.sh"
ok 'App：安装失败不记账' '[ ! -e "$D/.runtime/app-installed-by-module" ]'
svc; touch "$ROOT/fail_pm"; bash "$D/service.sh"
ok 'App：包管理没响应就不装' '[ ! -e "$ROOT/installs" ] && grep -q APP_SKIP "$D/.runtime/service.log"'
settle() { # 等卸载脚本的后台部分结束，最多 20 秒
  if ! command -v pgrep >/dev/null; then /usr/bin/sleep 5; return; fi
  for i in $(seq 200); do pgrep -f "$D/uninstall.sh" >/dev/null || return; /usr/bin/sleep 0.1; done
}
svc; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/' "$D/config.conf"; bash "$D/service.sh"; mkdir -p "$ROOT/data/vendor/dolby"; echo db > "$ROOT/data/vendor/dolby/x"
bash "$D/uninstall.sh"; rm -rf "$D"; settle
ok '卸载：恢复音效中心' '[ "$(cat "$ROOT/center")" = enabled ]'
ok '卸载：卸掉模块装的 App' '[ ! -e "$ROOT/app" ]'
ok '卸载：清掉早期文件，保留杜比数据' '[ ! -e "$P" ] && [ -e "$ROOT/data/vendor/dolby/x" ]'
svc; echo "$ROOT/data/app/mine/base.apk" > "$ROOT/app"; bash "$D/service.sh"; rm -f "$ROOT/pmlog"; bash "$D/uninstall.sh"; settle
ok '卸载：你自己装的 App 不动，也不碰音效中心' '[ -e "$ROOT/app" ] && [ ! -e "$ROOT/pmlog" ]'

# 系统播放器 AC3
PL=system_ext/lib64/liboplusmediaplayerservice.so
NU=system/lib64/libmediaplayerservice.so
WITH_NU=
nhex() { dd if="$ROOT/proc/77/mem" bs=1 skip=$((0x4100000 + 0x$1)) count=${2:-4} 2>/dev/null | od -An -v -tx1 | tr -d ' \n'; }
nput() { printf "$2" | dd of="$ROOT/proc/77/mem" bs=1 seek=$((0x4100000 + 0x$1)) conv=notrunc 2>/dev/null; }
hex() { dd if="$ROOT/proc/77/mem" bs=1 skip=$((0x4000000 + 0x$1)) count=4 2>/dev/null | od -An -tx1 | tr -d ' \n'; }
fresh_player() { # 系统播放器刚启动：内存里是原来的指令
  mkdir -p "$ROOT/proc/77" "$ROOT/system_ext/lib64"
  echo lib > "$ROOT/$PL"
  sed -i "s/^PLAYER_STOCK=.*/PLAYER_STOCK=$(h "$ROOT/$PL")/" "$D/stock.conf"
  rm -f "$ROOT/proc/77/mem"; truncate -s $((0x4030000)) "$ROOT/proc/77/mem"
  printf '\000\003\000\064' | dd of="$ROOT/proc/77/mem" bs=1 seek=$((0x401b454)) conv=notrunc 2>/dev/null
  printf '\340\004\000\064' | dd of="$ROOT/proc/77/mem" bs=1 seek=$((0x401bdfc)) conv=notrunc 2>/dev/null
  { echo "04000000-0400e000 r--p 00000000 fe:14 1 $ROOT/$PL"; echo "0400e000-04021000 r-xp 0000e000 fe:14 1 $ROOT/$PL"; } > "$ROOT/proc/77/maps"
  if [ -n "$WITH_NU" ]; then
    mkdir -p "$ROOT/system/lib64"; echo nu > "$ROOT/$NU"
    sed -i "s/^NUPLAYER_STOCK=.*/NUPLAYER_STOCK=$(h "$ROOT/$NU")/" "$D/stock.conf"
    truncate -s $((0x4300000)) "$ROOT/proc/77/mem"
    nput d62d8 '\150\007\111\071'
    { echo "04100000-0417b000 r--p 00000000 fe:14 2 $ROOT/$NU"; echo "0417b000-0427f000 r-xp 0007b000 fe:14 2 $ROOT/$NU"; } >> "$ROOT/proc/77/maps"
  fi
  sed -i '/svc_debug_pid.media=/d' "$ROOT/props"; echo init.svc_debug_pid.media=77 >> "$ROOT/props"
}
play() { echo "$1.0" > "$ROOT/proc/uptime"; bash "$D/player.sh"; }
pl() { new; start_boot; early; pfd; inject; gate; fresh_player; }
plog() { grep -q "$1" "$D/.runtime/player.log"; }
fixed() { [ "$(hex 1b454)" = 18000014 ] && [ "$(hex 1bdfc)" = 27000014 ]; }
untouched() { [ "$(hex 1b454)" = 00030034 ] && [ "$(hex 1bdfc)" = e0040034 ]; }
ok 'AC3：两处指令表正确' '[ "$(cut -f1-3 "$TPL/player.tsv" | tr "\t\n" "  ")" = "1b454 00030034 18000014 1bdfc e0040034 27000014 " ]'
ok 'AC3：系统播放器启动时会自动运行' 'grep -qx "on property:init.svc.media=running" "$TPL/initrc/dolby.rc" && [ "$(tail -n 1 "$TPL/initrc/dolby.rc")" = "    start mio-dolby-player" ]'
pl; before=$(h "$ROOT/$PL"); play 20
ok 'AC3：两处都改好，文件没动' 'fixed && plog "OK 已修改 2 处" && [ "$(h "$ROOT/$PL")" = "$before" ]'
ok 'AC3：其他位置一个字节都没动' '[ "$(stat -c %s "$ROOT/proc/77/mem")" = $((0x4030000)) ] && [ "$(tr -d "\000" < "$ROOT/proc/77/mem" | wc -c)" = 4 ]'
play 300
ok 'AC3：重复运行不出错' 'fixed && [ "$(grep -c "OK 已修改" "$D/.runtime/player.log")" = 2 ]'
fresh_player; play 900
ok 'AC3：系统播放器重启后重新改好' 'fixed && [ ! -e "$D/.runtime/player.off" ]'
pl; for t in 20 30 40; do fresh_player; play $t; done
ok 'AC3：快速重启两次以内还会改' 'fixed && [ ! -e "$D/.runtime/player.off" ]'
fresh_player; play 50
ok 'AC3：第三次快速重启就停手' 'untouched && grep -q 反复重启 "$D/.runtime/player.off"'
good_service; bash "$D/service.sh"; start_boot; early; pfd; inject; gate; fresh_player; play 20
ok 'AC3：停手后下次开机也不改' 'untouched && bound && plog "OFF 系统播放器反复重启"'
sed -i 's/^FIX_AC3=.*/FIX_AC3=0/' "$D/config.conf"; play 30; sed -i 's/^FIX_AC3=.*/FIX_AC3=1/' "$D/config.conf"; play 40
ok 'AC3：改成 0 再改回 1 可以重试' 'fixed'
pl; sed -i 's/^FIX_AC3=.*/FIX_AC3=0/' "$D/config.conf"; play 20
ok 'AC3：设为不修就不改' 'untouched'
pl; echo other > "$ROOT/$PL"; play 20
ok 'AC3：系统播放器版本不同就不改' 'untouched && plog 版本不同'
pl; printf '\001' | dd of="$ROOT/proc/77/mem" bs=1 seek=$((0x401bdfc)) conv=notrunc 2>/dev/null; play 20
ok 'AC3：有一处对不上就都不改' '[ "$(hex 1b454)" = 00030034 ] && plog 和预期不同'
pl; : > "$ROOT/proc/77/maps"; play 20
ok 'AC3：库没加载就放弃' 'untouched && plog 没有加载'
pl; sed -i '/svc_debug_pid.media=/d' "$ROOT/props"; play 20
ok 'AC3：系统播放器不在就放弃' 'untouched && plog SKIP'
pl; /usr/bin/chmod 0444 "$ROOT/proc/77/mem"; play 20
ok 'AC3：写不进去会如实记录' 'untouched && plog "FAIL 没有写进去"'
pl; touch "$D/disable"; play 20
ok 'AC3：模块已停用就不改' 'untouched'
new; start_boot; fresh_player; play 20
ok 'AC3：本次开机没启用模块就不改' 'untouched'
pl; echo x > "$P/blocked"; play 20
ok 'AC3：保护已触发就不改' 'untouched'
pl; play 20; good_service; bash "$D/service.sh"
ok 'AC3：不影响稳定检查' 'grep -q STABLE "$D/.runtime/service.log"'

# 系统播放器 12 声道
WITH_NU=1
NUCODE=$(od -An -v -tx1 "$HERE/patch/out/nuplayer.bin" | tr -d ' \n')
nfixed() { [ "$(nhex d62d8)" = aaa00294 ] && [ "$(nhex 17e580 72)" = "$NUCODE" ]; }
nclean() { [ "$(nhex d62d8)" = 68074939 ]; }
ok '空间音频：指令表里最后才改调用的地方' '[ "$(tail -n 1 "$TPL/nuplayer.tsv" | cut -f1-3 | tr "\t" " ")" = "d62d8 68074939 aaa00294" ] && [ "$(wc -l < "$TPL/nuplayer.tsv")" = 18 ] && ! head -n 17 "$TPL/nuplayer.tsv" | cut -f1 | grep -qv ^17e5'
pl; play 20
ok '空间音频：两个库都改好' 'fixed && nfixed && plog "空间音频：OK 已修改 18 处" && plog "s OK 已修改 2 处"'
ok '空间音频：其他位置没动' '[ "$(tr -d "\000" < "$ROOT/proc/77/mem" | wc -c)" = $((4 + 4 + $(tr -d "\000" < "$HERE/patch/out/nuplayer.bin" | wc -c))) ]'
play 300
ok '空间音频：重复运行不出错' 'nfixed && [ "$(grep -c "空间音频：OK" "$D/.runtime/player.log")" = 2 ] && [ ! -e "$D/.runtime/player.off" ]'
pl; sed -i 's/^FIX_SPAT=.*/FIX_SPAT=0/' "$D/config.conf"; play 20
ok '空间音频：设为不管就只修 AC3' 'fixed && nclean'
pl; sed -i 's/^FIX_AC3=.*/FIX_AC3=0/' "$D/config.conf"; play 20
ok '空间音频：不修 AC3 也能单独用' 'untouched && nfixed'
pl; sed -i 's/^FIX_AC3=.*/FIX_AC3=0/; s/^FIX_SPAT=.*/FIX_SPAT=0/' "$D/config.conf"; play 20
ok '空间音频：两个都关就什么都不改' 'untouched && nclean'
pl; echo other > "$ROOT/$NU"; play 20
ok '空间音频：播放器版本不同只跳过这一项' 'fixed && nclean && plog "空间音频：SKIP 系统播放器和适配的版本不同"'
pl; nput 17e590 '\001'; play 20
ok '空间音频：空白处不空就不改' 'fixed && nclean && [ "$(nhex 17e580)" = 00000000 ] && plog "空间音频：SKIP 内容和预期不同：17e590"'
pl; nput d62d8 '\001'; play 20
ok '空间音频：调用处对不上就不改' 'fixed && [ "$(nhex 17e580)" = 00000000 ] && plog "空间音频：SKIP 内容和预期不同：d62d8"'
pl; echo other > "$ROOT/$PL"; play 20
ok '空间音频：AC3 那项跳过不影响这项' 'untouched && nfixed'
pl; for t in 20 30 40 50; do fresh_player; play $t; done
ok '空间音频：反复重启时两项都停' 'untouched && nclean && grep -q 反复重启 "$D/.runtime/player.off"'
pl; echo x > "$P/blocked"; play 20
ok '空间音频：保护已触发就不改' 'untouched && nclean'
WITH_NU=

# 空间音频的标记
spat_run() { # 日志内容；返回写过的标记
  printf '%s\n' "$@" > "$ROOT/spat.txt"
  echo init.svc_debug_pid.vendor.audio-hal-aidl=66 >> "$ROOT/props"
  : > "$ROOT/setprops"
  bash "$D/spat.sh"
}
marks() { sed -n 's/^debug.mio.dolby.spat //p' "$ROOT/setprops" | tr '\n' ' '; }
sp() { new; start_boot; early; pfd; inject; gate; }
L1='setDevice, mCurrentDevice 0x80, dev_id 1'
L2='setDevice, mCurrentDevice 0x2, dev_id 0'
LN='setSpatializationLevel: NONE'
LM='setSpatializationLevel: MULTICHANNEL'
ok '标记：音频服务启动时自动运行' 'grep -x -A1 "on property:init.svc.vendor.audio-hal-aidl=running" "$TPL/initrc/dolby.rc" | grep -qx "    restart mio-dolby-spat"'
sp; spat_run "$L1" "$LN" "$LM"
ok '标记：耳机打开、开始处理' '[ "$(marks)" = "0 1 2 0 " ]'
ok '标记：只看音频服务的空间音频日志' 'grep -q -- "--pid=66 .* -s OplusSpatEffect_AIDL:D -e " "$ROOT/logcat.args" && ! grep -q "\*:" "$ROOT/logcat.args"'
sp; spat_run "$L1" "$LM" "$LN" "$LM"
ok '标记：换歌时短暂停一下不来回切' '[ "$(marks)" = "0 1 2 0 " ]'
sp; spat_run "$L1" "$LM" "$LN" WAIT4 "$LM"
ok '标记：停 3 秒以上才算没在处理' '[ "$(marks)" = "0 1 2 1 2 0 " ]'
sp; spat_run "$L1" "$LM" 'release()' "$L2" "$LN"
ok '标记：关掉马上清掉，扬声器不算开着' '[ "$(marks)" = "0 1 2 0 " ]'
sp; spat_run "$L2" "$LN" "$LM"
ok '标记：扬声器在处理' '[ "$(marks)" = "0 3 0 " ]'
sp; spat_run 'release() out 0x0 0x0' 'releaseProfileBuffers start!' '--------- beginning of main' 'setDevice() supportDevice 128 mCurrentDevice 128 x' ''
ok '标记：无关的行不理' '[ "$(marks)" = "0 " ]'
sp; spat_run "$L1" "$LM" 'setDevice same device, mCurrentDevice 0x80'
ok '标记：同一个设备再报一次不变' '[ "$(marks)" = "0 1 2 0 " ]'
dumps() { # 等级 在处理的音轨数 设备
  printf 'Output thread 0xb4, name AudioOut_D, tid 1, type 0 (MIXER):\n  Output devices: 0x2 (SPEAKER)\nOutput thread 0xb5, name AudioOut_15D, tid 2, type 7 (SPATIALIZER):\n  Output devices: %s (X)\nOutput thread 0xb6, name Z, tid 3, type 2 (DUPLICATING):\n  Output devices: 0x4 (Y)\n' "$3" > "$ROOT/dump.media.audio_flinger"
  printf 'Other:\n  Num Active Tracks: 9\n\n Spatializer:\n  Supported levels: [ NONE MULTICHANNEL], mLevel: %s\n  Num Active Tracks: %s\n  EffectHandle: 0xb4\n' "$1" "$2" > "$ROOT/dump.media.audio_policy"
}
# 音频信息小程序
ai() { new; start_boot; early; pfd; inject; gate; printf '#!/bin/bash
echo "$*" >> "$ROOT/ai"
' > "$D/audioinfo"; /usr/bin/chmod +x "$D/audioinfo"; }
ai; bash "$D/audioinfo.sh"
ok '音频信息：退出会再启动，最多 10 次' '[ "$(wc -l < "$ROOT/ai")" = 10 ] && grep -qxF "$D/quiet.dex" "$ROOT/ai" && grep -q STOP "$D/.runtime/audioinfo.log"'
ai; sed -i 's/^AUDIO_INFO=.*/AUDIO_INFO=0/' "$D/config.conf"; bash "$D/audioinfo.sh"
ok '音频信息：设置为不提供就不启动' '[ ! -e "$ROOT/ai" ]'
ai; touch "$D/disable"; bash "$D/audioinfo.sh"
ok '音频信息：模块停用就不启动' '[ ! -e "$ROOT/ai" ]'
ai; echo x > "$P/blocked"; bash "$D/audioinfo.sh"
ok '音频信息：保护触发就不启动' '[ ! -e "$ROOT/ai" ]'
svc; bash "$D/service.sh"
ok '音频信息：确认稳定后启动' 'grep -qx "ctl.start mio-dolby-info" "$ROOT/setprops"'
svc; sed -i 's/codec=running/codec=restarting/' "$ROOT/props"; bash "$D/service.sh"
ok '音频信息：不稳定时不启动' '! grep -q "ctl.start mio-dolby-info" "$ROOT/setprops"'
ok '音频信息：登记了后台服务，不会自己启动' 'grep -A5 "^service mio-dolby-info " "$TPL/initrc/dolby.rc" | grep -qx "    disabled" && ! grep -q "start mio-dolby-info" "$TPL/initrc/dolby.rc"'
first() { echo init.svc_debug_pid.vendor.audio-hal-aidl=66 >> "$ROOT/props"; : > "$ROOT/setprops"; bash "$D/spat.sh"; set -- $(marks); echo "$1"; }
sp; dumps MULTICHANNEL 1 0x80; ok '标记：中途启动，耳机正在处理' '[ "$(first)" = 2 ]'
sp; dumps MULTICHANNEL 0 0x80; ok '标记：中途启动，耳机开着没处理' '[ "$(first)" = 1 ]'
sp; dumps NONE 0 0x2; ok '标记：中途启动，没开' '[ "$(first)" = 0 ]'
sp; dumps MULTICHANNEL 2 0x2; ok '标记：中途启动，扬声器正在处理' '[ "$(first)" = 3 ]'
sp; : > "$ROOT/dump.media.audio_flinger"; printf ' Spatializer:\n  mLevel: MULTICHANNEL\n  Num Active Tracks: 1\n' > "$ROOT/dump.media.audio_policy"; ok '标记：找不到空间音频线程就算没开' '[ "$(first)" = 0 ]'
sp; first > /dev/null
ok '标记：读不到日志时会停，不会一直转' '[ "$(grep -c OplusSpat "$ROOT/logcat.args")" = 30 ] && grep -q STOP "$D/.runtime/spat.log" && [ "$(getprop debug.mio.dolby.spat)" = 0 ]'
sp; : > "$ROOT/setprops"; bash "$D/spat.sh"
ok '标记：音频服务不在就算没开' '[ "$(getprop debug.mio.dolby.spat)" = 0 ] && [ ! -e "$ROOT/logcat.args" ]'
sp; echo debug.mio.dolby.spat=2 >> "$ROOT/props"; sed -i 's/^FIX_SPAT=.*/FIX_SPAT=0/' "$D/config.conf"; bash "$D/spat.sh"
ok '标记：设为不管就清掉并退出' '[ "$(getprop debug.mio.dolby.spat)" = 0 ] && [ ! -e "$ROOT/logcat.args" ]'
sp; touch "$D/disable"; bash "$D/spat.sh"
ok '标记：模块已停用就不运行' '[ ! -e "$ROOT/logcat.args" ]'
new; start_boot; bash "$D/spat.sh"
ok '标记：本次开机没启用模块就不运行' '[ ! -e "$ROOT/logcat.args" ]'
sp; echo x > "$P/blocked"; bash "$D/spat.sh"
ok '标记：保护已触发就不运行' '[ ! -e "$ROOT/logcat.args" ]'

# 出错存档
tomb() { # 编号 程序 pid 时间
  mkdir -p "$ROOT/data/tombstones"
  {
    echo "Process name is $2"; echo "Build fingerprint: 'x'"; echo "Timestamp: $4"; echo 'Process uptime: 0s'; echo "Cmdline: $2"
    echo "pid: $3, ppid: 1, tid: 9, name: binder:$3_2  >>> $2 <<<"; echo 'signal 7 (SIGBUS), code 1 (BUS_ADRALN), fault addr 0x9 (read)'
    echo '    x0  ffff'; echo 'backtrace:'; echo '      #00 pc 00000000002dc490  /system_ext/lib64/a.so (f+16)'; echo 'memory near x2:'; echo '    SECRETMEM'
  } > "$ROOT/data/tombstones/tombstone_$1"
}
state() { sed -i "/^init\.svc\.$1=/d" "$ROOT/props"; echo "init.svc.$1=$2" >> "$ROOT/props"; }
cr() { new; start_boot; early; pfd; inject; gate; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; mkdir -p "$ROOT/data/tombstones"; }
crash() { bash "$D/crash.sh"; }
dirs() { ls -1 "$L/crash" 2>/dev/null | grep -c '^[0-9]'; }
lines() { if [ -e "$L/errors.log" ]; then wc -l < "$L/errors.log"; else echo 0; fi; }
DC=/system_ext/bin/hw/dolbycodecservice
RC="$TPL/initrc/dolby.rc"
ok '存档：六个服务出错都会触发' 'for s in mio-dolby-codec mio-dolby-hidl mio-dolby-dms media audioserver vendor.audio-hal-aidl; do grep -x -A2 "on property:init.svc.$s=restarting" "$RC" | grep -qx "    start mio-dolby-crash" || return 1; done'
ok '存档：解码服务启动时开始记录，重启时先停' 'grep -x -A1 "on property:init.svc.mio-dolby-codec=running" "$RC" | grep -qx "    start mio-dolby-log" && grep -x -A1 "on property:init.svc.mio-dolby-codec=restarting" "$RC" | grep -qx "    stop mio-dolby-log"'
cr; state mio-dolby-codec restarting; tomb 16 $DC 100 '2026-12-03 00:34:28.9+0100'
mkdir -p "$L"; echo 'C2SoftAc4Dec: -> initDecoder' > "$L/codec.log"; crash; X="$L/crash/$(ls "$L/crash" | grep '^[0-9]')"
ok '存档：崩溃记录原样存下' '[ "$(dirs)" = 1 ] && gzip -dc "$X/tombstone-mio-dolby-codec-100.txt.gz" | cmp -s - "$ROOT/data/tombstones/tombstone_16"'
ok '存档：总表记了一行' '[ "$(lines)" = 1 ] && grep -q "mio-dolby-codec 崩溃：signal 7 (SIGBUS)，pid=100，发生于 2026-12-03 00:34:28，详情 crash/" "$L/errors.log"'
ok '存档：存了解码服务之前的日志' 'grep -q initDecoder "$X/codec.txt"'
ok '存档：摘要有崩溃位置，没有内存内容' 'grep -q "#00 pc" "$X/info.txt" && grep -qF "$(sed -n "s/^version=//p" "$HERE/module/module.prop")" "$X/info.txt" && ! grep -q SECRETMEM "$X/info.txt"'
ok '存档：系统日志只取指定标签，去掉通知' 'grep -q "allocate(c2.dolby" "$X/audio.txt" && ! grep -qi notification "$X/audio.txt" && grep -q -- "-s CCodec:D" "$ROOT/logcat.args" && ! grep -q "\*:" "$ROOT/logcat.args" && ! grep -q NuPlayer "$ROOT/logcat.args"'
ok '存档：内核日志只留相关行' 'grep -q "mio-dolby-codec.*SIGBUS" "$X/info.txt" && grep -q "Service .media. (pid 5)" "$X/info.txt" && ! grep -q mediadrm "$X/info.txt"'
state mio-dolby-codec running; crash; crash
ok '存档：同一次崩溃不重复存' '[ "$(dirs)" = 1 ] && [ "$(lines)" = 1 ]'
good_service; bash "$D/service.sh"; start_boot; early; pfd; inject; gate; state mio-dolby-codec running; crash
ok '存档：重启手机后记录还在，也不重复存' 'bound && [ "$(dirs)" = 1 ] && [ "$(lines)" = 1 ]'
tomb 16 $DC 100 '2026-12-04 10:00:00.1+0100'; crash
ok '存档：同一进程号的新崩溃算新的' '[ "$(dirs)" = 2 ] && [ "$(lines)" = 2 ]'
cr; tomb 01 com.example.app 5 '2026-12-03 00:00:00.1+0100'; tomb 02 "$DC.fake" 6 '2026-12-03 00:00:00.1+0100'; crash
ok '存档：别的程序崩溃不管' '[ "$(dirs)" = 0 ] && [ "$(lines)" = 0 ] && [ ! -e "$L/crash/.new" ]'
cr; state media restarting; crash
ok '存档：没有崩溃记录的重启也记' '[ "$(dirs)" = 1 ] && grep -q "media 重启，没有找到崩溃记录" "$L/errors.log"'
cr; state media restarting; state mio-dolby-codec restarting; tomb 03 $DC 7 '2026-12-03 00:00:00.1+0100'; tomb 04 /system/bin/mediaserver 8 '2026-12-03 00:00:00.2+0100'; crash
ok '存档：两个服务一起崩也都存' '[ "$(dirs)" = 1 ] && [ "$(lines)" = 2 ] && [ "$(ls "$L"/crash/2*/tombstone-*.gz | wc -l)" = 2 ]'
cr; tomb 16 $DC 100 '2026-12-03 00:34:28.9+0100'; tomb 17 $DC 101 '2026-12-03 00:58:54.8+0100'; crash
ok '存档：能补存之前漏掉的' '[ "$(lines)" = 2 ] && [ ! -e "$(ls -d "$L"/crash/2*)/audio.txt" ]'
cr; sed -i 's/^SAVE_LOG=.*/SAVE_LOG=0/' "$D/config.conf"; state media restarting; tomb 16 $DC 1 '2026-12-03 00:34:28.9+0100'; crash; echo init.svc_debug_pid.mio-dolby-codec=88 >> "$ROOT/props"; bash "$D/codeclog.sh"
ok '存档：设为不存就什么都不写' '[ ! -e "$L" ]'
new; start_boot; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; state media restarting; crash
ok '存档：模块没生效时不记别人的错' '[ ! -e "$L" ]'
cr; i=0; while [ $i -lt 25 ]; do i=$((i+1)); tomb 05 $DC $i "2026-12-03 01:00:$i.1+0100"; crash; done
ok '存档：反复崩溃会停，文件夹有上限' '[ "$(lines)" = 21 ] && grep -q 出错太多 "$L/errors.log" && [ "$(dirs)" = 15 ]'
good_service; bash "$D/service.sh"; start_boot; early; pfd; inject; gate; tomb 05 $DC 99 '2026-12-03 02:00:00.1+0100'; crash
ok '存档：下次开机重新计数' '[ "$(lines)" = 22 ] && [ "$(dirs)" = 15 ]'
cr; echo init.svc_debug_pid.mio-dolby-codec=88 >> "$ROOT/props"; bash "$D/codeclog.sh"
ok '存档：平时只记解码服务一个进程' 'grep -q -- "--pid=88 " "$ROOT/logcat.args" && grep -q -- "-f $L/codec.log -r 128 -n 2 AidlBufferPool:S AidlBufferPoolAcc:S \*:D" "$ROOT/logcat.args" && grep -q "解码服务启动，pid=88" "$L/codec.log"'
cr; bash "$D/codeclog.sh"
ok '存档：拿不到进程号就不记' '[ ! -e "$ROOT/logcat.args" ] && [ ! -e "$L/codec.log" ]'
cr; good_service; bash "$D/service.sh"
ok '存档：稳定检查时补存，并确认记录在跑' 'grep -qx "ctl.start mio-dolby-crash" "$ROOT/setprops" && grep -qx "ctl.start mio-dolby-log" "$ROOT/setprops" && [ "$(lines)" = 0 ]'
cr; good_service; sed -i 's/^init.svc.mio-dolby-codec=.*/init.svc.mio-dolby-codec=stopped/' "$ROOT/props"; bash "$D/service.sh"
ok '存档：稳定检查没过也记' 'grep -q "开机检查没通过：杜比解码服务没有运行" "$L/errors.log" && grep -qx "ctl.start mio-dolby-crash" "$ROOT/setprops"'
new; start_boot; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; echo sys.boot_completed=1 >> "$ROOT/props"; echo 测试 > "$P/skip"; bash "$D/service.sh"
ok '存档：没生效的原因也记' 'grep -q "本次开机没有生效：测试" "$L/errors.log"'
pl; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; printf '\001' | dd of="$ROOT/proc/77/mem" bs=1 seek=$((0x401bdfc)) conv=notrunc 2>/dev/null; play 20
ok '存档：AC3 没改成也记' 'grep -q "系统播放器 AC3：SKIP 内容和预期不同" "$L/errors.log"'
WITH_NU=1; pl; WITH_NU=; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; play 20
ok '存档：AC3 正常时不记' '[ ! -e "$L" ]'
cr; mkdir -p "$L"; seq 1 400 > "$L/errors.log"; state media restarting; crash
ok '存档：总表有上限' '[ "$(lines)" = 300 ] && tail -n 1 "$L/errors.log" | grep -q 重启'
svc; L="$ROOT/data/adb/dolby_pjz110_fix/logs"; mkdir -p "$L"; echo x > "$L/errors.log"; bash "$D/uninstall.sh"; settle
ok '存档：卸载时删除，不碰别的' '[ ! -e "$ROOT/data/adb/dolby_pjz110_fix" ] && [ -e "$ROOT/data/adb/ksu/bin/busybox" ]'

# 两个库的补丁
in_zip() { unzip -p "$ZIP" "$1" 2>/dev/null | sha256sum | cut -d' ' -f1; }
SRC="$HERE/一加13官方c17103杜比全景+解码器_KSU_1.zip"
AIDL=system/vendor/lib64/soundfx/libswdapaidl.so
HAL=system/system_ext/lib64/libdmshal_dolby.so
AC4=system/system_ext/lib64/libcodec2_soft_ac4dec_dolby.so
APK=system/system_ext/priv-app/LunarisDolby.apk
orig() { case "$1" in "$APK") echo system/system_ext/priv-app/LunarisDolby/LunarisDolby.apk ;; system/system_ext/lib64/*/*) echo "$1" ;; system/system_ext/lib64/*) echo "system/system_ext/lib64/dolbyaidl/${1##*/}" ;; *) echo "$1" ;; esac; }
ok '补丁：杜比音效那个库是补好的' '[ "$(in_zip $AIDL)" = 4ea073f978f64c61e6cc0fad5ae16111c1eb905812cd291599a5c4a177dca5e9 ]'
ok '不建新目录：没有放进 dolbyaidl 或 /vendor/etc/dolby' '! unzip -p "$ZIP" files.tsv | cut -f2 | grep -qE "^/(system_ext/lib64/dolbyaidl|vendor/etc/dolby)/" && ! unzip -l "$ZIP" | grep -qE "lib64/dolbyaidl/|vendor/etc/dolby/"'
ok '不建新目录：杜比 App 直接放进 /system_ext/priv-app' 'unzip -p "$ZIP" files.tsv | cut -f1,2 | grep -qx "$APK	/${APK#system/}" && ! unzip -l "$ZIP" | grep -q "LunarisDolby/" && unzip -p "$ZIP" labels.tsv | grep -q "^$APK	0644	u:object_r:" && ! unzip -p "$ZIP" install-app.sh | grep -q "LunarisDolby/" && unzip -p "$ZIP" install-app.sh | grep -qxF "APK=\"\$M/$APK\""'
ok '音频信息：小程序、App 和生成时的一致' '( while read -r s f; do case "$f" in *.apk) f=$APK ;; esac; [ "$(in_zip "$f")" = "$s" ] || exit 1; done < "$HERE/app/out/sha256.txt" ) && unzip -Z "$ZIP" audioinfo | grep -q "^-rwxr-xr-x"'
ok '不建新目录：两个服务从 /system_ext/lib64 找库' '( for f in dolbycodecservice vendor.dolby.dms.service; do unzip -p "$ZIP" system/system_ext/bin/hw/$f | grep -qa "\$ORIGIN/../../lib64/dolbyaidl" && exit 1; unzip -p "$ZIP" system/system_ext/bin/hw/$f | grep -qa "\$ORIGIN/../../lib64" || exit 1; done )'
ok '不建新目录：杜比配置改读 /odm/etc/dolby' '( for f in system/system_ext/lib64/libdlbdsservice_dolby.so system/vendor/lib64/libdlbdsservice.so; do unzip -p "$ZIP" $f | grep -qa "/vendor/etc/dolby" && exit 1; unzip -p "$ZIP" $f | grep -qa "/odm/etc////dolby/dax-default.xml" || exit 1; done )'
ok '补丁：AC4 解码器是补好的' '[ "$(in_zip $AC4)" = 2b22e8c322b8c7994571e97ab1b842e4e8555d47ab79bc6b77742ebd6ddee072 ]'
ok '补丁：解码器那个库是补好的' '[ "$(in_zip $HAL)" = 53b86a55f9a43dd7fdf0cdf4441db5746d7e7102a2bba1e1b97f74fe8b320e04 ]'
# AC4 解码器改过的地方（从 0 数的 4 字节，每处都得改到）：代码段大小 2 处（0x140、0x148）、
# 两条调用（崩溃修复，0x2cf3cc、0x2cf4f0）、多声道/7.1.4 9 处、客户端只留 2 声道地方的 7 处；另外只有代码段末尾的补丁代码（0x2e25c0 起 6712 字节）
ac4_diff_ok() {
  cmp -l <(unzip -p "$SRC" "$(orig $AC4)") <(unzip -p "$ZIP" $AC4) | awk '
    BEGIN { n = split("320 328 2945588 2945996 2946288 2948844 2949500 2950368 2951928 2952664 2952752 2958584 2958612 2966904 2946376 2946692 2946856 2946860 2946872 2946996 2947592", a, " "); for (i = 1; i <= n; i++) want[a[i]] = 1 }
    { o = $1 - 1; k = o - o % 4; if (k in want) seen[k] = 1; else if (o < 3024320 || o >= 3031032) bad = 1 }
    END { for (k in want) if (!(k in seen)) bad = 1; exit bad }'
}
ok '补丁：AC4 解码器只改了该改的地方' 'ac4_diff_ok'
_NDK_BIN=${NDK_BIN:-}
[ -z "$_NDK_BIN" ] && [ -n "$ANDROID_NDK_HOME" ] && _NDK_BIN=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin | awk '{print $1}')
[ -z "$_NDK_BIN" ] && [ -x /f/sdk/android/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-objdump.exe ] && _NDK_BIN=/f/sdk/android/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin
_PY=$(command -v python3 2>/dev/null || command -v python 2>/dev/null || true)
if [ -n "$_NDK_BIN" ] && { [ -x "$_NDK_BIN/llvm-objdump" ] || [ -x "$_NDK_BIN/llvm-objdump.exe" ]; } && [ -n "$_PY" ]; then
  ok '补丁：AC4 多声道代码逐条执行' 'NDK_BIN="$_NDK_BIN" PYTHONIOENCODING=utf-8 "$_PY" "$HERE/patch/run_hook_ac4.py" "$ZIP" > "$W/ac4.log" 2>&1 && tail -1 "$W/ac4.log" | grep -q "失败 0 ；.*没跑到的 \[\]"'
else
  echo '跳过  补丁：AC4 多声道代码逐条执行（未找到 NDK llvm-objdump 或 python；可设置 NDK_BIN 后另跑 python patch/run_hook_ac4.py）'
fi
same=0; diff=
while IFS=$'	' read -r s _ _; do # 除了补过的库、精简过的解码清单和游戏杜比加的几个文件，都和原模块一样
  if [ "$(in_zip "$s")" = "$(unzip -p "$SRC" "$(orig "$s")" | sha256sum | cut -d' ' -f1)" ]; then same=$((same+1)); else diff="$diff ${s##*/}"; fi
done < <(unzip -p "$ZIP" files.tsv)
ok '补丁：其他文件和原模块完全一样' '[ "$(echo $diff | tr " " "
" | sort | tr "
" " ")" = "LunarisDolby.apk audio_effects_config.xml dolbycodecservice libcodec2_soft_ac4dec_dolby.so libdlbdsservice.so libdlbdsservice_dolby.so libdmshal_dolby.so libspatializerparamstorage.so libswdapaidl.so libswgdp.so libswgdpaidl.so media_codecs_c2_audio.xml vendor.dolby.dms.service " ] && [ "$same" = 43 ]'
ok '补丁：文件大小没变，登记表对得上' '[ "$(unzip -p "$ZIP" files.tsv | awk -F"	" -v a=$AIDL -v b=$HAL -v c=$AC4 "\$1==a||\$1==b||\$1==c{print \$3}" | sort | tr "
" " ")" = "337721 348113 3664001 " ]'
if command -v gcc >/dev/null; then
  ok '补丁：设备换算 18 种情况' 'gcc -O2 -o "$W/test_hook" "$HERE/patch/test_hook.c" && [ "$("$W/test_hook" | grep -c ^通过)" = 18 ] && "$W/test_hook" | grep -qx "合计：失败 0"'
  ok '补丁：解码器问设备 56 种情况' 'gcc -O2 -o "$W/test_hook_dms" "$HERE/patch/test_hook_dms.c" && [ "$("$W/test_hook_dms" | grep -c ^通过)" = 56 ] && "$W/test_hook_dms" | grep -qx "合计：失败 0"'
else
  echo '跳过  补丁：设备换算、问设备（没有 gcc）'
fi
if command -v gcc >/dev/null && command -v python3 >/dev/null; then
  ok '音频信息：小程序 72 项' 'python3 "$HERE/tests/test_audioinfo.py" "$HERE/app/helper/audioinfo.c" > "$W/ai.log" 2>&1 && grep -qx "小程序合计：通过 72，失败 0" "$W/ai.log"'
else
  echo '跳过  音频信息小程序（没有 gcc 或 python3）'
fi

# 刷入
flash() { # 已有 $D 时相当于更新
  N="$ROOT/data/adb/modules_update/dolby_pjz110_fix"
  mkdir -p "$ROOT/data/adb/modules_update"; cp -R "$ROOT/pkg" "$N"
  printf '#!/bin/bash\nexit 0\n' > "$ROOT/data/adb/ksud"; /usr/bin/chmod +x "$ROOT/data/adb/ksud"
  ( MODPATH="$N" KSU=true; export MODPATH KSU
    abort() { echo "ABORT $*"; exit 1; }; ui_print() { echo "$*"; }
    set_perm() { :; }; set_perm_recursive() { :; }
    . "$N/customize.sh" ) > "$ROOT/flash.log" 2>&1
}
new; cp -R "$D" "$ROOT/pkg"; echo fx > "$ROOT/odm/etc/audio_effects_config.xml"; sed -i "s/^EFFECTS_STOCK=.*/EFFECTS_STOCK=$(h "$ROOT/odm/etc/audio_effects_config.xml")/" "$ROOT/pkg/stock.conf"; rm -f "$ROOT/pkg/skip_mount"
rm -rf "$D" "$P"; flash
ok '首次刷入：成功，不动应用' '[ -e "$N/skip_mount" ] && [ -e "$P/gate.sh" ] && ! grep -q ABORT "$ROOT/flash.log" && [ ! -e "$ROOT/pmlog" ]'
ok '首次刷入：默认不停用音效中心' 'grep -qx FREEZE_OPLUS=0 "$N/config.conf"'
ok '首次刷入：AC4 默认输出 7.1.4，IMS 默认原样双声道 + 2 档调音' 'grep -qx AC4_MC=1 "$N/config.conf" && grep -qx AC4_IMS=0 "$N/config.conf" && grep -qx AC4_TUNE=2 "$N/config.conf"'
ok '首次刷入：启动配置写好了路径' '! grep -q @PREINIT@ "$N/initrc/dolby.rc" && grep -q "$P/gate.sh" "$N/initrc/dolby.rc"'
mv "$N" "$D"; sed -i 's/^FREEZE_OPLUS=.*/FREEZE_OPLUS=1/; s/^FIX_AC3=.*/FIX_AC3=0/; s/^FIX_SPAT=.*/FIX_SPAT=0/; s/^AC4_MC=.*/AC4_MC=0/; s/^AC4_IMS=.*/AC4_IMS=1/; s/^AC4_TUNE=.*/AC4_TUNE=3/; s/^AUDIO_INFO=.*/AUDIO_INFO=0/; s/^SAVE_LOG=.*/SAVE_LOG=0/' "$D/config.conf"; mkdir -p "$D/.runtime"; echo a > "$D/.runtime/app-installed-by-module"; echo a > "$D/.runtime/player.off"
start_boot; early; pfd; inject; gate
# 假手机里的文件内容是空白，登记成“已装本模块时的内容”
sed -i "s/^EFFECTS_OURS=.*/EFFECTS_OURS=$(h "$ROOT/odm/etc/audio_effects_config.xml")/" "$ROOT/pkg/stock.conf"
flash
ok '更新模块：保留设置和记账' 'grep -qx FREEZE_OPLUS=1 "$N/config.conf" && grep -qx FIX_AC3=0 "$N/config.conf" && grep -qx FIX_SPAT=0 "$N/config.conf" && grep -qx AC4_MC=0 "$N/config.conf" && grep -qx AC4_IMS=1 "$N/config.conf" && grep -qx AC4_TUNE=3 "$N/config.conf" && grep -qx AUDIO_INFO=0 "$N/config.conf" && grep -qx SAVE_LOG=0 "$N/config.conf" && [ ! -e "$N/.runtime/player.off" ] && [ -e "$N/.runtime/app-installed-by-module" ] && ! grep -q ABORT "$ROOT/flash.log"'
rm -rf "$N"; sed -i '/^AC4_MC=/d; /^AC4_IMS=/d; /^AC4_TUNE=/d' "$D/config.conf"; flash
ok '从旧版更新：旧设置里没有的新项用默认' 'grep -qx AC4_MC=1 "$N/config.conf" && grep -qx AC4_IMS=0 "$N/config.conf" && grep -qx AC4_TUNE=2 "$N/config.conf" && grep -qx FIX_AC3=0 "$N/config.conf" && ! grep -q ABORT "$ROOT/flash.log"'
# 装着旧版时系统读到的是旧版替换的音效配置（例如 1.4.0 还没登记游戏音效），它的校验值在 EFFECTS_OLD 里
FX="$ROOT/odm/etc/audio_effects_config.xml"; cp "$FX" "$ROOT/fx.keep"
grep -q '^EFFECTS_OLD=' "$ROOT/pkg/stock.conf" || echo 'EFFECTS_OLD=""' >> "$ROOT/pkg/stock.conf"
echo old-version > "$FX"; sed -i "s/^EFFECTS_OLD=\"/EFFECTS_OLD=\"$(h "$FX") /" "$ROOT/pkg/stock.conf"
rm -rf "$N"; flash
ok '从旧版更新：读到旧版替换的音效配置也能刷入' '! grep -q ABORT "$ROOT/flash.log" && [ -e "$P/gate.sh" ]'
rm -rf "$N"; echo someone-else > "$FX"; flash
ok '音效配置不认识（例如别的模块改过）：拒绝刷入' 'grep -q "ABORT 系统音效配置与适配版本不同" "$ROOT/flash.log"'
cp "$ROOT/fx.keep" "$FX"
rm -rf "$N"; echo changed > "$ROOT/$MAN1"; flash
ok '系统清单不同：拒绝刷入' 'grep -q "ABORT 系统清单与适配版本不同" "$ROOT/flash.log"'
rm -rf "$N"; mkdir -p "$ROOT/data/adb/modules/dolby_pjz110_nm"; flash; rm -rf "$ROOT/data/adb/modules/dolby_pjz110_nm"
ok '还装着测试版：拒绝刷入' 'grep -q "ABORT 请先卸载之前的测试版" "$ROOT/flash.log"'
echo
echo "合计：通过 $pass，失败 $fail，用时 $SECONDS 秒"
[ "$fail" = 0 ]
