# 在 Linux（WSL）上测后台小程序：认人、固定命令、只交出公共存储里的音频文件。用法：python3 test_audioinfo.py 源码.c
import array, os, shutil, socket, subprocess, sys, tempfile, time
src = sys.argv[1]
w = tempfile.mkdtemp()
music = w + '/storage/'
os.makedirs(music); os.makedirs(w + '/private'); os.makedirs(w + '/app')
fake = w + '/dumpsys'
open(fake, 'w').write("""#!/bin/bash
case "$3" in
  media.audio_flinger) printf 'AF\\n'; head -c 300000 /dev/zero | tr '\\0' x ;;
  media.resource_manager) printf '    Pid: 1\\n        Name: c2.dolby.ac4.decoder\\n  Events logs (most recent at top):\\n secret\\n' ;;
  media.extractor) printf 'Available\\nRecent extractors, most recent first:\\n  12-03: MPEG4Extractor for mime NULL, source X(fd(/mnt/My Song, pid 9.m4a)), pid 3588: active\\n    track {mime: (char*) audio/eac3} : active\\n' ;;
  bluetooth_manager) printf 'private 11:22\\n a\\000b\\n  x mCodecConfig: {codecName:LDAC}\\n' ;;
  media.audio_policy) printf 'Other\\n Spatializer:\\n  mLevel: MULTICHANNEL\\n  Desired: WORLD_RELATIVE, Actual RELATIVE_WORLD\\n  CommandLog:\\n  secret\\n  SpatializerPoseController:\\n    autoRecenterWindowDuration: 6000.0000 ms\\n    autoRecenterRotationalThreshold: 0.183260 radians\\n   ReCenterHistory:\\n    12-06 13:29:13.117 recenter Head from calculate: head movement\\n    12-06 13:30:12.780 recenter Head from calculate: head movement\\n   SensorPoseProvider:\\n' ;;
  sensorservice) printf '0x01000002) Test Buds  | BT | type: android.sensor.head_tracker(37) | perm: n/a\\nTest Buds: last 2 events\\n\t 1 (ts=10.1, wall=12:00:00) 0.10, 0.20, 0.30, 0.00, 0.00, 0.00,\\n\t 2 (ts=10.2, wall=12:00:01) -0.15, -0.69, -2.95, 0.11, 0.12, 0.19,\\nOther\\n' ;;
  media.player) printf ' Client
  AttributionSource(AttributionSourceState{pid: 25329, uid: 10678, deviceId: 0, packageName: com.salt.music, attributionTag: (null), token: binder:0xb4}), connId(2), status(0), looping(false)
  url(https://secret.example/song.m4a)
 Client
  AttributionSource(AttributionSourceState{pid: 777, uid: 1, packageName: x}), connId(3)
 No media recorder client
' ;;
  slow) sleep 30 ;;
esac
""")
app = w + '/app_process'
open(app, 'w').write('#!/bin/bash\necho "ok $CLASSPATH $*"\n')
sp_bin = w + '/setprop'
pfile = w + '/props.txt'
cfile = w + '/config.conf'
open(sp_bin, 'w').write('#!/bin/bash\necho "$1=$2" >> "%s"\n' % pfile)
open(pfile, 'w').write('debug.mio.dolby.ac4mc=12\ndebug.mio.dolby.ac4ims=0\ndebug.mio.dolby.ac4tune=2\n')
open(cfile, 'w').write('# keep comment\nAC4_MC=1\nAC4_IMS=0\nAC4_TUNE=2\nSAVE_LOG=1\n')
# 假的 hrir.sh：记住档位；档 1 装作失败（例如原厂文件不对）
hrir = w + '/hrir.sh'
open(hrir, 'w').write('''#!/bin/bash
f=%s/hrir.state
[ -e $f ] || echo 2 > $f
if [ "$1" = status ]; then echo "hrircfg $(cat $f) $(cat $f)"; exit 0; fi
[ "$1" = 1 ] && { echo "HRIR 1 fail 原厂文件不对"; exit 1; }
echo $1 > $f; echo "HRIR $1 ok"
''' % w)
os.chmod(fake, 0o755); os.chmod(app, 0o755); os.chmod(sp_bin, 0o755); os.chmod(hrir, 0o755)
name = 'dolby_test_%d' % os.getpid()
exe = w + '/audioinfo'
q = lambda k, v: '-D%s="%s"' % (k, v)
def build(out, data):
    subprocess.check_call(['gcc', '-O1', '-g', '-fsanitize=address,undefined', '-Wall', '-Wextra', '-Wno-unused-result', '-D_GNU_SOURCE', '-include', 'stddef.h', '-include', 'strings.h', q('SOCKET_NAME', name), q('APP_DATA', data),
                           q('DUMPSYS', fake), q('APP_PROCESS', app), q('MUSIC', music), q('PROC', w + '/proc'), q('LOGCAT', w + '/logcat'), q('LOGS_DIR', w + '/logs'), q('SETPROP', sp_bin), q('MODULE_CONF', cfile), q('SH', '/bin/bash'), q('HRIR_SH', hrir), src, '-o', out])
# 假的 logcat：记下参数，吐出 logcat.out；假的模块日志：旧的线程、别的进程的同号线程、同一线程更早的记录
open(w + '/logcat', 'w').write('#!/bin/bash\necho "$*" > %s/logcat.args\ncat %s/logcat.out 2>/dev/null\n' % (w, w))
os.chmod(w + '/logcat', 0o755)
# 新格式（1.3.2 起）看 objects；FF 是 1.3.1 的旧格式（没有 objects，2 声道就是没有对象）
FN = lambda pid, t, ch, obj: '12-07 12:10:01.552  %d %d I DolbyFix: AC4 first frame: %d ch, objects %d\n' % (pid, t, ch, obj)
FF = lambda pid, t, ch:'12-07 01:46:34.552  %d %d I DolbyFix: AC4 first frame: %d ch, OAMD 16 B 0002000c0211004426000ff108602000\n' % (pid, t, ch)
CK = lambda pid, t, v, at: '%s  %d %d D Ac4DecWrapper: channel_config(0x%x) in dlb_ac4dec_v2_decode\n' % (at, pid, t, v)
os.makedirs(w + '/logs')
open(w + '/logs/codec.log.1', 'w').write(''.join(FF(2738, t, 2) for t in range(100, 130)))
open(w + '/logs/codec.log', 'w').write(FF(2738, 12171, 2) + FF(2738, 12171, 12) + FF(999, 6000, 2))
build(exe, w + '/app')
# 假的杜比解码服务（进程 2738）：12171 是在解码的 AC4（一阵一阵地跑），5000 是 Amazon 备着的 AC4（不动），7000 是别的解码器（一直在跑）
TASK = w + '/proc/2738/task/'
def thread(t, comm, ns=1000):
    os.makedirs(TASK + str(t), exist_ok=True)
    open(TASK + '%d/comm' % t, 'w').write(comm + '\n')
    schedstat(t, ns)
def schedstat(t, ns):
    open(TASK + '%d/schedstat.tmp' % t, 'w').write('%d 5000 7\n' % ns); os.replace(TASK + '%d/schedstat.tmp' % t, TASK + '%d/schedstat' % t)
for t, comm in ((2738, 'dolbycodecservi'), (12171, 'lby.ac4.decoder'), (5000, 'c2.dolby.ac4.de'), (7000, 'c2.android.flac')): thread(t, comm)
running = {12171, 7000}
def spin():
    ns = 1000
    while running is not None:
        ns += 1
        for t in list(running): schedstat(t, ns)
        time.sleep(0.4)    # 真机上 Amazon 约 0.4 秒解一阵
import threading
threading.Thread(target=spin, daemon=True).start()
open(music + 'a.flac', 'wb').write(b'fLaC' + b'0' * 5000)
open(music + 'b.m4a', 'wb').write(b'\0\0\0\x18ftyp' + b'0' * 900)
open(music + 'c.txt', 'wb').write(b'text')
open(w + '/private/d.flac', 'wb').write(b'secret')
os.mkfifo(music + 'e.flac')
fs = [open(music + 'a.flac', 'rb', buffering=0), open(music + 'b.m4a', 'rb', buffering=0), open(music + 'c.txt', 'rb'), open(w + '/private/d.flac', 'rb'), os.fdopen(os.open(music + 'e.flac', os.O_RDONLY | os.O_NONBLOCK), 'rb')]
fs[0].read(1234)
env = dict(os.environ, media='0', mediaextractor='0', PROP_FILE=pfile, ASAN_OPTIONS='detect_leaks=0', **{'mio-dolby-codec': '2738'})
good = bad = 0
def ok(what, cond, detail=None):
    global good, bad
    if cond: good += 1; print('通过 ', what)
    else: bad += 1; print('失败 ', what, '' if detail is None else detail)
def start(x):
    p = subprocess.Popen([x, '/m/quiet.dex'], env=env)
    for _ in range(50):
        try:
            s = socket.socket(socket.AF_UNIX); s.connect('\0' + name); s.close(); return p
        except OSError: time.sleep(0.1)
    raise SystemExit('小程序没起来')
def ask(t, raw=False):
    s = socket.socket(socket.AF_UNIX); s.settimeout(12); s.connect('\0' + name)
    try: s.sendall(t if raw else (t + '\n').encode())
    except BrokenPipeError: pass
    if raw: s.shutdown(socket.SHUT_WR)
    out, fds = b'', []
    while True:
        try: d, anc, _, _ = s.recvmsg(65536, socket.CMSG_SPACE(16))
        except ConnectionResetError: break
        for l, ty, c in anc:
            a = array.array('i'); a.frombytes(c[:len(c) // 4 * 4]); fds += list(a)
        if not d: break
        out += d
    s.close()
    return out, fds
p = start(exe)
try:
    d, _ = ask('flinger'); ok('整份转储能传完', d.startswith(b'AF\n') and len(d) == 300003)
    ok('解码器：不带历史', ask('codecs')[0] == b'    Pid: 1\n        Name: c2.dolby.ac4.decoder\n  ')
    d = ask('extractor')[0].decode(); ok('拆文件：去掉文件名，保留进程号', 'Song' not in d and ', pid 3588: active' in d and 'audio/eac3' in d and d.startswith('mediaserver 0\n'))
    ok('系统播放器：只给客户端进程号，不带网址和包名', ask('player')[0] == b'25329\n777\n')
    # 系统日志里 12171 判成没对象（新），模块日志文件里同号线程最后一行是 12 声道（线程号复用的旧记录）：认系统日志的
    # （新格式：12171 没对象、但按 AC4_IMS=1 交了 12 声道）
    open(w + '/logcat.out', 'w').write('noise\n' + FN(2738, 12171, 12, 0) + FN(2738, 5000, 12, 1)[:40] + '\n')
    t0 = time.time(); r = ask('ac4')[0]
    ok('AC4：有 AC4 线程在跑就算在解码，看到就回答；没对象就报出来（交给空间音频的 12 声道也算）', r == b'ac4 1 1 1 0 0 0\n' and time.time() - t0 < 1.5, r)
    ok('AC4：只看杜比解码服务里钩子（DolbyFix）和原厂外层（Ac4DecWrapper）的日志', open(w + '/logcat.args').read().split() == ['-d', '-b', 'main', '-v', 'threadtime', '--pid=2738', '-s', 'DolbyFix:I', 'Ac4DecWrapper:D'])
    os.remove(w + '/logcat.out'); os.remove(w + '/logcat.args')
    ok('AC4：系统日志滚掉了也记得', ask('ac4')[0] == b'ac4 1 1 1 0 0 0\n')
    ok('AC4：每次都再看一眼系统日志（中途换了种类会再打一行）', os.path.exists(w + '/logcat.args'))
    # 核心报告的节目类型：原厂外层打的 channel_config(0x..)。0xa / 0x8 是 IMS，0x0 是对象内容，其它是普通声道；同一线程认时间最新的
    open(w + '/logcat.out', 'w').write(CK(2738, 12171, 0xa, '12-07 12:10:01.560') + CK(999, 12171, 0x0, '12-07 12:10:05.000') + CK(2738, 4242, 0x0, '12-07 12:10:05.000'))
    ok('AC4：核心说是 IMS（别的进程、已经没有的线程不算）', ask('ac4')[0] == b'ac4 1 1 1 1 0 0\n')
    open(w + '/logcat.out', 'w').write(CK(2738, 12171, 0x0, '12-07 12:20:00.000') + CK(2738, 12171, 0xa, '12-07 12:10:01.560'))
    ok('AC4：中途换成对象内容，认时间新的那一行（不看先后顺序）', ask('ac4')[0] == b'ac4 1 1 1 0 1 0\n')
    open(w + '/logcat.out', 'w').write(CK(2738, 12171, 0x2, '12-07 12:30:00.000'))
    ok('AC4：别的数值是普通声道', ask('ac4')[0] == b'ac4 1 1 1 0 0 1\n')
    open(w + '/logcat.out', 'w').write(CK(2738, 12171, 0x8, '12-07 12:40:00.000'))
    ok('AC4：0x8 也是 IMS', ask('ac4')[0] == b'ac4 1 1 1 1 0 0\n')
    head = '12-07 12:50:00.000  2738 12171 D Ac4DecWrapper: '
    open(w + '/logcat.out', 'w').write('\n'.join([head + 'channel_config(0x', head + 'channel_config(0x0) in other', head + 'channel_config(0xzz) in dlb_ac4dec_v2_decode', head + 'channel_config(0x0)',
                                                  '12-07 12:50:00.000  2738 D Ac4DecWrapper: channel_config(0x0) in dlb_ac4dec_v2_decode', 'Ac4DecWrapper: channel_config(0x0) in dlb_ac4dec_v2_decode',
                                                  head + 'x' * 300 + 'channel_config(0x0) in dlb_ac4dec_v2_decode']) + '\n')
    ok('AC4：残缺、格式不对、太长的行不认', ask('ac4')[0] == b'ac4 1 1 1 1 0 0\n')
    # 两个 AC4 解码器同时在解码：各报各的
    thread(6500, 'lby.ac4.decoder'); running.add(6500)
    open(w + '/logcat.out', 'w').write(CK(2738, 6500, 0x0, '12-07 12:41:00.000'))
    ok('AC4：两个同时在解码，一个 IMS 一个对象', ask('ac4')[0] == b'ac4 2 1 1 1 1 0\n')
    running.discard(6500); shutil.rmtree(TASK + '6500')
    # 系统日志滚掉了、后来模块的日志文件才落盘：文件里时间更新的也认；更旧的不盖掉已经知道的
    os.remove(w + '/logcat.out')
    saved = open(w + '/logs/codec.log').read()
    open(w + '/logs/codec.log', 'a').write(CK(2738, 12171, 0x0, '12-07 12:45:00.000'))
    ok('AC4：日志文件里更新的一行也认', ask('ac4')[0] == b'ac4 1 1 1 0 1 0\n')
    open(w + '/logs/codec.log', 'a').write(CK(2738, 12171, 0xa, '12-07 12:00:00.000'))
    ok('AC4：日志文件里更旧的不盖掉', ask('ac4')[0] == b'ac4 1 1 1 0 1 0\n')
    open(w + '/logs/codec.log', 'a').write(CK(2738, 12171, 0xa, '01-01 00:00:01.000'))
    ok('AC4：跨年（月份变小、差了半年以上）也算更新', ask('ac4')[0] == b'ac4 1 1 1 1 0 0\n')
    open(w + '/logs/codec.log', 'w').write(saved)
    # 换一首：12171 释放，6000 是新的 AC4 解码器在跑，只有别的进程的同号线程判过没对象：不算
    running.discard(12171); shutil.rmtree(TASK + '12171'); thread(6000, 'lby.ac4.decoder'); running.add(6000)
    ok('AC4：别的进程的同号线程不算，不知道就不报没对象', ask('ac4')[0] == b'ac4 1 1 0 0 0 0\n')
    open(w + '/logcat.out', 'w').write(FN(2738, 6000, 12, 1))
    ok('AC4：有对象不报', ask('ac4')[0] == b'ac4 1 1 0 0 0 0\n')
    # 旧线程号又被用上（12171 重新出现，新的一首）：之前记的已经忘了，文件里的 12 声道才算
    thread(12171, 'lby.ac4.decoder'); running.add(12171); running.discard(6000)
    ok('AC4：线程没了就忘掉，不拿旧判断', ask('ac4')[0] == b'ac4 1 1 0 0 0 0\n')
    # 1.3.1 的旧格式：2 声道就是没有对象
    running.discard(12171); thread(7100, 'lby.ac4.decoder'); running.add(7100)
    open(w + '/logcat.out', 'w').write(FF(2738, 7100, 2))
    ok('AC4：旧格式的 2 声道也认成没对象', ask('ac4')[0] == b'ac4 1 1 1 0 0 0\n')
    running.discard(7100)
    t0 = time.time(); r = ask('ac4')[0]
    ok('AC4：AC4 线程都不动就是 0（Amazon 备着的那个），别的解码器在跑不算', r == b'ac4 0 1 0 0 0 0\n' and 1.0 < time.time() - t0 < 3, r)
    for t in (12171, 5000, 6000, 7100): shutil.rmtree(TASK + str(t))
    ok('AC4：没有 AC4 线程就说不知道', ask('ac4')[0] == b'ac4 0 0 0 0 0 0\n')
    ok('ac4cfg：读取初始 IMS/调音/多声道状态', ask('ac4cfg')[0] == b'ac4cfg 0 2 1\n')
    ok('set_ac4ims 1：实时写属性并同步 config.conf', ask('set_ac4ims 1')[0] == b'ok\n' and ask('ac4cfg')[0] == b'ac4cfg 1 2 1\n' and 'AC4_IMS=1\n' in open(cfile).read() and '# keep comment\n' in open(cfile).read())
    ok('set_ac4tune 3：实时写属性并同步 config.conf', ask('set_ac4tune 3')[0] == b'ok\n' and ask('ac4cfg')[0] == b'ac4cfg 1 3 1\n' and 'AC4_TUNE=3\n' in open(cfile).read() and 'SAVE_LOG=1\n' in open(cfile).read())
    ok('set_ac4ims/tune 归零正常', ask('set_ac4ims 0')[0] == b'ok\n' and ask('set_ac4tune 0')[0] == b'ok\n' and ask('ac4cfg')[0] == b'ac4cfg 0 0 1\n')
    for badq in ('set_ac4ims 2', 'set_ac4ims 10', 'set_ac4ims 1;id', 'set_ac4tune 4', 'set_ac4tune -1', 'set_ac4tune 2x'):
        ok('乱设“%s”：拒绝执行' % badq, ask(badq)[0] == b'')
    ok('hrircfg：读设置和生效的档', ask('hrircfg')[0] == b'hrircfg 2 2\n')
    ok('set_hrir 0：脚本成功才写 config.conf', ask('set_hrir 0')[0] == b'ok\n' and ask('hrircfg')[0] == b'hrircfg 0 0\n' and 'HRIR=0\n' in open(cfile).read() and '# keep comment\n' in open(cfile).read())
    ok('set_hrir 1：脚本失败就回 fail，不改 config.conf', ask('set_hrir 1')[0] == b'fail\n' and 'HRIR=0\n' in open(cfile).read())
    ok('set_hrir 3：FABIAN', ask('set_hrir 3')[0] == b'ok\n' and ask('hrircfg')[0] == b'hrircfg 3 3\n' and 'HRIR=3\n' in open(cfile).read())
    ok('set_hrir 2：切回默认', ask('set_hrir 2')[0] == b'ok\n' and 'HRIR=2\n' in open(cfile).read())
    for badq in ('set_hrir 4', 'set_hrir -1', 'set_hrir 2;id', 'set_hrir', 'set_hrir 22'):
        ok('乱设“%s”：拒绝执行' % badq, ask(badq)[0] == b'')
    ok('蓝牙：只要编码那一行，前面夹着空字符也读得到', ask('bluetooth')[0] == b'mCodecConfig: {codecName:LDAC}\n')
    sp = ask('spatial')[0].decode(); ok('空间音频：提取 Spatializer 头与自动回正信息，不带日志', 'Desired: WORLD_RELATIVE' in sp and 'secret' not in sp and 'autoRecenterWindowDuration: 6000' in sp and 'LastRecenterHead: 12-06 13:30:12.780' in sp)
    hp = ask('headpose')[0].decode(); ok('头部姿态：提取最新一条头追事件', 'name=Test Buds\n' in hp and 'pose=10.200000 -0.1500 -0.6900 -2.9500' in hp)
    sb = ask('spatial_bridge')[0].decode(); ok('空间音频原生桥：通过 app_process 拉起 SpatialBridge', sb == 'ok /m/quiet.dex /system/bin org.lunaris.dolby.info.SpatialBridge\n')
    ok('关通知：固定命令', ask('quiet')[0].decode() == 'ok CLASSPATH_X'.replace('CLASSPATH_X', '/m/quiet.dex /system/bin org.lunaris.dolby.info.QuietChannel %d\n' % os.getuid()))
    ls = sorted(ask('files %d' % os.getpid())[0].decode().split('\n')[:-1])
    ok('列文件：只有公共存储里的两个音频文件', len(ls) == 2 and not any('flac' in l for l in ls))
    row = next(l.split() for l in ls if l.split()[1] == str(fs[0].fileno()))
    ok('列文件：大小和读到的位置', row[3:] == ['5004', '1234'])
    d, f = ask('open %d %s %s' % (os.getpid(), row[1], row[2]))
    ok('打开：交出一个只读文件', d == b'ok\n' and len(f) == 1 and os.pread(f[0], 4, 0) == b'fLaC')
    try: os.write(f[0], b'x'); w_ok = True
    except OSError: w_ok = False
    os.lseek(f[0], 3000, 0)
    ok('打开：不能写', not w_ok)
    ok('打开：不影响播放器读到的位置', fs[0].tell() == 1234)
    ok('打开：编号对不上就不给', ask('open %d %s 1' % (os.getpid(), row[1])) == (b'gone\n', []))
    for what, x in (('普通文件', fs[2]), ('应用私有的音频', fs[3]), ('管道', fs[4])):
        ok('打开：%s不给' % what, ask('open %d %d %d' % (os.getpid(), x.fileno(), os.fstat(x.fileno()).st_ino))[1] == [])
    for t in ('', 'x', 'flinger x', 'files', 'files -1', 'files 1 2', 'files 99999999', 'open 1 2', 'open 0 0 0', 'open -5 -5 5', 'open 1 2 3 4', 'flinger;id'):
        ok('乱问“%s”：不回答、不出错' % t, ask(t)[0] in (b'', b'gone\n'))
    ok('超长、没有换行：不回答', ask(b'A' * 5000, True)[0] == b'')
    ok('问完还活着', p.poll() is None and ask('codecs')[0] != b'')
finally: p.kill(); p.wait()
other = w + '/other'; build(other, '/proc/1')   # 属主是 root 的目录：当前用户不是它
if os.getuid() != 0:
    p = start(other)
    try: ok('不是杜比 App：一概不回答', ask('flinger')[0] == b'' and ask('files %d' % os.getpid())[0] == b'')
    finally: p.kill(); p.wait()
else:
    build(other, '/nonexistent'); p = start(other)
    try: ok('杜比 App 没装：一概不回答', ask('flinger')[0] == b'')
    finally: p.kill(); p.wait()
running = None; time.sleep(0.5)   # 先停掉假的解码线程
shutil.rmtree(w)
print('小程序合计：通过 %d，失败 %d' % (good, bad))
sys.exit(bad != 0)
