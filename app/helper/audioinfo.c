// 给杜比 App 的“音频信息”通知提供系统状态。以 root 运行，一问一答，平时睡着不耗电。
// 只回答杜比 App 自己（按连接方的 uid 认人）；只会做下面这几件固定的事，不接受任意命令：
//   flinger / codecs / extractor / bluetooth / spatial / headpose  系统音频、空间音频与头部姿态状态
//   player                                     在用系统播放器（MediaPlayer）的应用进程号，一行一个（不给别的）
//   ac4                                        真在解码的 AC4 解码器个数、其中第一帧判成没有对象的个数，以及核心报告的
//                                              节目类型（IMS / 对象 / 普通声道）各有几个（只回数字）
//   ac4cfg                                     读取当前 AC4 IMS 与调音设置（ac4cfg <ims> <tune> <mc>）
//   set_ac4ims <0|1>                           实时切换 debug.mio.dolby.ac4ims 并写入 config.conf
//   set_ac4tune <0|1|2|3>                      实时切换 debug.mio.dolby.ac4tune 并写入 config.conf
//   hrircfg                                    空间音频头部模型：设置的档、实际生效的档（hrircfg <设置> <生效>）
//   set_hrir <0|1|2|3>                         切换头部模型（模块的 hrir.sh：NoMount 路径规则），成功才写入 config.conf
//   files <进程>                               该应用和系统播放服务在公共存储里开着的音频文件（只给编号，不给名字）
//   open <进程> <描述符> <编号>                 把其中一个文件以只读方式交给 App 去认格式
//   quiet                                      关掉“杜比后台服务”那条通知
//   spatial_bridge                             拉起 SpatialBridge 长连接：读系统头部姿态；按 App 指令回正、
//                                              或临时旋转耳机里的声场（setSpatializerGlobalTransform）。
//                                              这是唯一会改动系统声场的命令；断开、退出或被杀时自动清零复原。
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#ifdef __ANDROID__
#include <sys/system_properties.h>
#endif

#ifndef SOCKET_NAME
#define SOCKET_NAME "dolby_pjz110_audioinfo"
#endif
#ifndef MUSIC
#define MUSIC "/storage/"
#endif
#ifndef APP_DATA
#define APP_DATA "/data/user_de/0/org.lunaris.dolby"
#endif
#ifndef DUMPSYS
#define DUMPSYS "/system/bin/dumpsys"
#endif
#ifndef APP_PROCESS
#define APP_PROCESS "/system/bin/app_process"
#endif
#ifndef PROC
#define PROC "/proc"
#endif
#ifndef LOGCAT
#define LOGCAT "/system/bin/logcat"
#endif
#ifndef LOGS_DIR
#define LOGS_DIR "/data/adb/dolby_pjz110_fix/logs"
#endif
#ifndef SETPROP
#define SETPROP "/system/bin/setprop"
#endif
#ifndef HRIR_SH
#define HRIR_SH "/data/adb/modules/dolby_pjz110_fix/hrir.sh"
#endif
#ifndef SH
#define SH "/system/bin/sh"
#endif
#ifndef MODULE_CONF
#define MODULE_CONF "/data/adb/modules/dolby_pjz110_fix/config.conf"
#endif
#define MAX_OUT (2 << 20)

static const char *dex;      // 关通知用的小程序

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000L + t.tv_nsec / 1000000;
}

// 运行固定命令，读它的输出；最多 limit 毫秒
static char *run(char *const argv[], char *const envp[], size_t *len, int limit) {
    int p[2];
    *len = 0;
    if (pipe2(p, O_CLOEXEC)) return NULL;
    pid_t pid = fork();
    if (pid < 0) { close(p[0]); close(p[1]); return NULL; }
    if (!pid) {
        int n = open("/dev/null", O_RDWR);
        if (n >= 0) { dup2(n, 0); dup2(n, 2); }
        dup2(p[1], 1);
        extern char **environ;
        execve(argv[0], argv, envp ? envp : environ);
        _exit(127);
    }
    close(p[1]);
    size_t cap = 256 << 10;
    char *b = malloc(cap + 1);
    long end = now_ms() + limit;
    while (b && *len < MAX_OUT) {
        long left = end - now_ms();
        struct pollfd f = {p[0], POLLIN, 0};
        if (left <= 0) break;
        int r = poll(&f, 1, (int)left);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) break;
        if (*len == cap) {
            char *n = realloc(b, cap * 2 + 1);
            if (!n) break;
            b = n;
            cap *= 2;
        }
        ssize_t n = read(p[0], b + *len, cap - *len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        *len += (size_t)n;
    }
    close(p[0]);
    kill(pid, SIGKILL);
    while (waitpid(pid, NULL, 0) < 0 && errno == EINTR) {}
    // 蓝牙的状态文字里会夹着空字符，不换掉的话后面的就读不到了
    for (size_t i = 0; b && i < *len; i++) if (!b[i]) b[i] = ' ';
    if (b) b[*len] = 0;
    return b;
}

static char *dumpsys(const char *name, size_t *len) {
    char *argv[] = {DUMPSYS, "-t", "4", (char *)name, NULL};
    return run(argv, NULL, len, 5000);
}

static void send_all(int s, const char *b, size_t n) {
    while (n) {
        ssize_t k = send(s, b, n, MSG_NOSIGNAL);
        if (k < 0 && errno == EINTR) continue;
        if (k <= 0) return;
        b += k;
        n -= (size_t)k;
    }
}

static void send_text(int s, const char *t) { send_all(s, t, strlen(t)); }

static void send_dump(int s, const char *name) {
    size_t n;
    char *b = dumpsys(name, &n);
    if (b) send_all(s, b, n);
    free(b);
}

static int service_pid(const char *svc) {
#ifdef __ANDROID__
    char k[96], v[PROP_VALUE_MAX] = "";
    snprintf(k, sizeof k, "init.svc_debug_pid.%s", svc);
    __system_property_get(k, v);
    return atoi(v);
#else
    char *v = getenv(svc);
    return v ? atoi(v) : 0;
#endif
}

// 在用的解码器：历史记录不要
static void codecs(int s) {
    size_t n;
    char *b = dumpsys("media.resource_manager", &n);
    if (!b) return;
    char *e = strstr(b, "Events logs");
    if (e) *e = 0;
    send_text(s, b);
    free(b);
}

// 最近拆的音频：去掉来源（里面可能有文件名）
static void extractor(int s) {
    size_t n;
    char *b = dumpsys("media.extractor", &n), head[40];
    snprintf(head, sizeof head, "mediaserver %d\n", service_pid("media"));
    send_text(s, head);
    if (!b) return;
    char *p = strstr(b, "Recent extractors");
    for (int i = 0; p && *p && i < 60; i++) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        char *from = strstr(p, ", source "), *to = strstr(p, ", pid ");
        if (from && to) for (char *q = strstr(to + 1, ", pid "); q; q = strstr(q + 1, ", pid ")) to = q;
        if (from && to && from < to) { send_all(s, p, (size_t)(from - p)); send_text(s, to); }
        else if (strstr(p, "track {")) send_text(s, p);
        send_text(s, "\n");
        p = e ? e + 1 : NULL;
    }
    free(b);
}

// 在用系统播放器的应用：只回进程号（dumpsys 里还有来源网址、文件名，不给）
static void player(int s) {
    size_t n;
    char *b = dumpsys("media.player", &n);
    for (char *p = b; p && (p = strstr(p, "AttributionSource(")); ) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        char *q = strstr(p, "{pid: ");
        if (q) {
            char out[24];
            int pid = atoi(q + 6);
            if (pid > 0) { snprintf(out, sizeof out, "%d\n", pid); send_text(s, out); }
        }
        p = e ? e + 1 : NULL;
    }
    free(b);
}

// 线程从开始到现在实际跑了多少纳秒（schedstat 第一项）；读不到是 0
static unsigned long long thread_run(int pid, int t) {
    char p[96];
    unsigned long long v = 0;
    snprintf(p, sizeof p, PROC "/%d/task/%d/schedstat", pid, t);
    FILE *f = fopen(p, "re");
    if (f) { if (fscanf(f, "%llu", &v) != 1) v = 0; fclose(f); }
    return v;
}

// 杜比解码服务日志里每个 AC4 解码线程的两样判断，按线程记住。系统日志只留几秒到几分钟，模块的日志文件又是成块写的
// （最新几行可能好几分钟都不落盘），所以两边都看，记在这里：
//   ch    第一帧有没有对象：AC4 钩子在 12 声道模式下打的 "AC4 first frame: N ch, objects 0|1"（1.3.1 的旧格式没有 objects，
//         N=2 即没有对象）。存 1（没有对象，如 IMS）或 2（有对象）。没有对象时也可能交 12 声道（AC4_IMS=1），所以看 objects 不看声道数。
//   kind  核心报告的输入节目类型：原厂外层打的 "channel_config(0x%x) in dlb_ac4dec_v2_decode"（模块让它在每个解码器的第一帧、
//         以及中途换了种类时都打，见 build.py 的 AC4_KIND_LOG）。0x0 是对象内容（A-JOC），0x8 / 0xa 是 IMS，其它是普通声道。
//         存 1（IMS）、2（对象）、3（普通声道）。
// 同一个线程认时间最新的那一行（线程号会循环复用，文件里可能有旧记录）；ch_at / kind_at 是那一行的时间。
struct ac4_thread { int pid, tid, ch, kind; long long ch_at, kind_at; };
static struct ac4_thread first[16];

// 日志行开头的 "月-日 时:分:秒.毫秒" 换成能比先后的数（认不出是 0）
static long long stamp(const char *l) {
    int mo, d, h, mi, sec, ms;
    if (sscanf(l, "%d-%d %d:%d:%d.%d", &mo, &d, &h, &mi, &sec, &ms) != 6) return 0;
    return ((((mo * 32LL + d) * 24 + h) * 60 + mi) * 60 + sec) * 1000 + ms + 1;
}

// a 这一行不比 b 旧。日志里没有年份：差了半年以上就当是跨了年
static int not_older(long long a, long long b) {
    const long long half = 6 * 32LL * 86400000;
    if (!b) return 1;
    if (!a) return 0;
    return a >= b ? a - b < half : b - a > half;
}

// 这个线程的那一格；没有就新占一格，满了返回 NULL
static struct ac4_thread *slot_of(int pid, int t) {
    int spare = -1;
    for (int i = 0; i < 16; i++) {
        if (first[i].pid == pid && first[i].tid == t) return &first[i];
        if (!first[i].tid && spare < 0) spare = i;
    }
    if (spare < 0) return NULL;
    memset(&first[spare], 0, sizeof first[spare]);
    first[spare].pid = pid;
    first[spare].tid = t;
    return &first[spare];
}

// 从一份日志里学：只看这个进程、现在还在的 AC4 线程（旧的不占位置）
static void learn(const char *text, int pid, const int *tid, int n) {
    static const char FF[] = "AC4 first frame: ", CC[] = "Ac4DecWrapper: channel_config(0x";
    for (const char *p = text; p && *p; ) {
        const char *e = strchr(p, '\n');
        size_t len = e ? (size_t)(e - p) : strlen(p);
        int ff = memmem(p, len, FF, sizeof FF - 1) != NULL, cc = !ff && memmem(p, len, CC, sizeof CC - 1) != NULL;
        if (ff || cc) {
            char l[256];                              // 只在这一行里认，不会读到下一行去
            if (len > sizeof l - 1) len = sizeof l - 1;
            memcpy(l, p, len);
            l[len] = 0;
            int lp = 0, t = 0, k = n;
            if (sscanf(l, "%*s %*s %d %d", &lp, &t) == 2 && lp == pid)
                for (k = 0; k < n && tid[k] != t; k++) {}
            struct ac4_thread *f = k < n ? slot_of(pid, t) : NULL;
            long long at = stamp(l);
            const char *m = f ? strstr(l, ff ? FF : CC) : NULL;
            if (m && ff) {
                int ch = 0, obj = -1;
                const char *o = strstr(m, ", objects ");
                if (o && sscanf(o + 10, "%d", &obj) != 1) obj = -1;
                if (sscanf(m + sizeof FF - 1, "%d", &ch) == 1 && ch > 0 && not_older(at, f->ch_at)) {
                    f->ch = (obj >= 0 ? obj == 0 : ch == 2) ? 1 : 2;
                    f->ch_at = at;
                }
            } else if (m) {
                unsigned v = 0;
                int used = 0;
                if (sscanf(m + sizeof CC - 1, "%x%n", &v, &used) == 1 && !strncmp(m + sizeof CC - 1 + used, ") in dlb_ac4dec_v2_decode", 25)
                    && not_older(at, f->kind_at)) {
                    f->kind = v == 8 || v == 10 ? 1 : v == 0 ? 2 : 3;
                    f->kind_at = at;
                }
            }
        }
        p = e ? e + 1 : NULL;
    }
}

// 系统日志每次都看（换了种类会再打一行）；模块的日志文件只在有变化、或还有线程不知道种类时才读
static void learn_from_logs(int pid, const int *tid, int n, int unknown) {
    char arg[32];
    snprintf(arg, sizeof arg, "--pid=%d", pid);
    char *argv[] = {LOGCAT, "-d", "-b", "main", "-v", "threadtime", arg, "-s", "DolbyFix:I", "Ac4DecWrapper:D", NULL};
    size_t len;
    char *b = run(argv, NULL, &len, 3000);
    if (b) learn(b, pid, tid, n);
    free(b);
    static const char *const name[] = { LOGS_DIR "/codec.log", LOGS_DIR "/codec.log.1" };
    static struct { long long size, sec, nsec; } seen[2];
    for (int f = 0; f < 2; f++) {
        struct stat st;
        if (stat(name[f], &st)) { memset(&seen[f], 0, sizeof seen[f]); continue; }
        int same = seen[f].size == (long long)st.st_size && seen[f].sec == (long long)st.st_mtim.tv_sec && seen[f].nsec == (long long)st.st_mtim.tv_nsec;
        if (same && !unknown) continue;
        FILE *fp = fopen(name[f], "re");
        if (!fp) continue;
        b = malloc((512 << 10) + 1);
        len = b ? fread(b, 1, 512 << 10, fp) : 0;
        fclose(fp);
        if (!b) continue;
        b[len] = 0;
        learn(b, pid, tid, n);
        free(b);
        seen[f].size = (long long)st.st_size;
        seen[f].sec = (long long)st.st_mtim.tv_sec;
        seen[f].nsec = (long long)st.st_mtim.tv_nsec;
    }
}

// AC4 解码器真在解码的有几个：杜比解码服务里每个 AC4 解码器有自己的线程（名字是 lby.ac4.decoder），
// 在解码就会一阵一阵地占用 CPU（Amazon 约 0.4 秒一阵）。系统资源管理只记开着的解码器——Amazon 切到普通歌曲时
// 会先建一个 AC4 解码器备着，有时连启动都做了，但一帧也不送，它的线程就一直不动。
// 最多看 1.2 秒，一看到有线程动了就回答。
// 只回 "ac4 <在解码的个数> <找没找到 AC4 解码器线程> <其中第一帧判成没有对象的个数> <其中核心报告是 IMS 的个数> <是对象内容的个数>
// <是普通声道的个数>"，日志内容不外传。后三个数加起来不到在解码的个数，就是还有解码器不知道种类（旧的解码库不打那行日志）。
static void ac4(int s) {
    int pid = service_pid("mio-dolby-codec"), tid[16], busy[16], n = 0, nbusy = 0, noobj = 0, kinds[4] = {0, 0, 0, 0};
    unsigned long long run0[16];
    char d[64];
    snprintf(d, sizeof d, PROC "/%d/task", pid);
    DIR *dir = pid > 0 ? opendir(d) : NULL;
    for (struct dirent *e; dir && n < 16 && (e = readdir(dir)); ) {
        int t = atoi(e->d_name);
        if (t <= 0) continue;
        char p[96], c[32] = "";
        snprintf(p, sizeof p, "%s/%d/comm", d, t);
        FILE *f = fopen(p, "re");
        if (!f) continue;
        if (!fgets(c, sizeof c, f)) c[0] = 0;
        fclose(f);
        if (!strstr(c, "ac4.de")) continue;          // c2.dolby.ac4.decoder 截出来的名字
        if (!(run0[n] = thread_run(pid, t))) continue;
        busy[n] = 0;
        tid[n++] = t;
    }
    if (dir) closedir(dir);
    for (int k = 0; n && !nbusy && k < 12; k++) {
        usleep(100000);
        for (int i = 0; i < n; i++) {
            unsigned long long v = thread_run(pid, tid[i]);
            if (v && v != run0[i]) { busy[i] = 1; nbusy++; }   // 释放掉了（读不到）不算
        }
    }
    // 忘掉已经没有的线程（换了解码服务进程也一样）
    for (int j = 0; j < 16; j++) {
        int live = 0;
        for (int i = 0; i < n; i++) live |= first[j].pid == pid && first[j].tid == tid[i];
        if (!live) memset(&first[j], 0, sizeof first[j]);
    }
    if (nbusy) {
        int unknown = 0;                              // 在解码的线程里还有不知道种类的
        for (int i = 0; i < n; i++) {
            int known = 0;
            for (int j = 0; busy[i] && j < 16; j++) known |= first[j].tid == tid[i] && first[j].kind;
            unknown |= busy[i] && !known;
        }
        learn_from_logs(pid, tid, n, unknown);
        for (int i = 0; i < n; i++)
            for (int j = 0; busy[i] && j < 16; j++)
                if (first[j].tid == tid[i]) { noobj += first[j].ch == 1; kinds[first[j].kind]++; break; }
    }
    char out[80];
    snprintf(out, sizeof out, "ac4 %d %d %d %d %d %d\n", nbusy, n > 0, noobj, kinds[1], kinds[2], kinds[3]);
    send_text(s, out);
}

static void bluetooth(int s) {
    size_t n;
    char *b = dumpsys("bluetooth_manager", &n);
    for (char *p = b; p && *p;) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        char *m = strstr(p, "mCodecConfig:");
        if (m) { send_text(s, m); send_text(s, "\n"); }
        p = e ? e + 1 : NULL;
    }
    free(b);
}

static void spatial(int s) {
    size_t n;
    char *b = dumpsys("media.audio_policy", &n);
    if (!b) return;
    char *p = strstr(b, "Spatializer:");
    for (int i = 0; p && *p && i < 24; i++) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        if (strstr(p, "CommandLog") || strstr(p, "SpatializerPoseController")) {
            p = e ? e + 1 : NULL;
            break;
        }
        send_text(s, p);
        send_text(s, "\n");
        p = e ? e + 1 : NULL;
    }
    // 顺带提取自动回正阈值与最近一次系统 recenter Head 时间戳，保持模型与系统声场严格同步
    char last_recenter[192] = "";
    int in_recenter = 0;
    while (p && *p) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        if (strstr(p, "IAudioPolicyService")) break;
        if (strstr(p, "autoRecenterWindowDuration:") || strstr(p, "autoRecenterRotationalThreshold:")) {
            send_text(s, p);
            send_text(s, "\n");
        } else if (strstr(p, "ReCenterHistory:")) {
            in_recenter = 1;
        } else if (in_recenter) {
            if (strstr(p, "SensorPoseProvider:") || strstr(p, "Pose (")) {
                in_recenter = 0;
            } else if (strstr(p, "recenter Head")) {
                const char *t = p;
                while (*t == ' ' || *t == '\t') t++;
                snprintf(last_recenter, sizeof last_recenter, "%s", t);
            }
        }
        p = e ? e + 1 : NULL;
    }
    if (last_recenter[0]) {
        send_text(s, "LastRecenterHead: ");
        send_text(s, last_recenter);
        send_text(s, "\n");
    }
    free(b);
}

static void headpose(int s) {
    size_t n;
    char *b = dumpsys("sensorservice", &n);
    if (!b) return;
    // 1) 找到 type: android.sensor.head_tracker(37) 那一行，提取传感器名字
    char name[128] = "";
    char *ht = strstr(b, "android.sensor.head_tracker(37)");
    if (ht) {
        char *ls = ht;
        while (ls > b && ls[-1] != '\n') ls--;
        char *rp = strchr(ls, ')');
        char *bar = strchr(ls, '|');
        if (rp && bar && rp < bar) {
            rp++;
            while (rp < bar && (*rp == ' ' || *rp == '\t')) rp++;
            while (bar > rp && (bar[-1] == ' ' || bar[-1] == '\t')) bar--;
            size_t len = (size_t)(bar - rp);
            if (len > 0 && len < sizeof name) {
                memcpy(name, rp, len);
                name[len] = 0;
            }
        }
    }
    if (!name[0]) { free(b); return; }
    char line[256];
    snprintf(line, sizeof line, "name=%s\n", name);
    send_text(s, line);

    // 2) 找到 "<name>: last " 区块，取最后一条事件（最新时间戳）
    char hdr[160];
    snprintf(hdr, sizeof hdr, "%s: last ", name);
    char *sec = strstr(b, hdr);
    if (sec) {
        char *p = strchr(sec, '\n');
        char *last = NULL;
        for (int i = 0; p && *p && i < 24; i++) {
            p++;
            if (*p != ' ' && *p != '\t') break;
            char *e = strchr(p, '\n');
            if (strstr(p, "ts=") && strchr(p, ')')) last = p;
            p = e;
        }
        if (last) {
            char *e = strchr(last, '\n');
            if (e) *e = 0;
            char *ts = strstr(last, "ts=");
            char *rp = strchr(last, ')');
            double tsv = ts ? strtod(ts + 3, NULL) : 0.0;
            if (rp) {
                float v[6] = {0};
                if (sscanf(rp + 1, " %f , %f , %f , %f , %f , %f",
                           &v[0], &v[1], &v[2], &v[3], &v[4], &v[5]) >= 3) {
                    snprintf(line, sizeof line, "pose=%.6f %.4f %.4f %.4f %.4f %.4f %.4f\n",
                             tsv, v[0], v[1], v[2], v[3], v[4], v[5]);
                    send_text(s, line);
                }
            }
        }
    }
    free(b);
}

static int audio_name(const char *path) {
    static const char *ext[] = {"flac", "mp3", "m4a", "m4b", "mp4", "mkv", "mka", "webm", "mov", "ts", "m2ts", "wav", "wave", "ec3", "eac3",
        "ac3", "ac4", "ogg", "oga", "opus", "aac", "ape", "dsf", "dff", "wv", "tta", "aif", "aiff", "caf", "alac", "wma", "mlp", "thd", "dts", "mp2", "amr", NULL};
    if (strncmp(path, MUSIC, sizeof MUSIC - 1) && (strncmp(path, "/mnt/", 5) || !strncmp(path, "/mnt/expand/", 12)) && strncmp(path, "/data/media/", 12)) return 0;
    const char *d = strrchr(path, '.');
    if (!d) return 0;
    for (int i = 0; ext[i]; i++) if (!strcasecmp(d + 1, ext[i])) return 1;
    return 0;
}

// 这个描述符是公共存储里的音频文件吗
static int audio_fd(int pid, int fd, struct stat *st, char link[64]) {
    char path[1024];
    snprintf(link, 64, "/proc/%d/fd/%d", pid, fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    if (n <= 0) return 0;
    path[n] = 0;
    return audio_name(path) && !stat(link, st) && S_ISREG(st->st_mode);
}

static void list_files(int s, int pid) {
    char dir[64], link[64];
    if (pid <= 1) return;
    snprintf(dir, sizeof dir, "/proc/%d/fd", pid);
    DIR *d = opendir(dir);
    if (!d) return;
    struct dirent *e;
    int count = 0;
    while (count < 32 && (e = readdir(d))) {
        if (!isdigit((unsigned char)e->d_name[0])) continue;
        struct stat st;
        int fd = atoi(e->d_name);
        if (!audio_fd(pid, fd, &st, link)) continue;
        long long pos = 0;
        char info[64], line[128];
        snprintf(info, sizeof info, "/proc/%d/fdinfo/%d", pid, fd);
        FILE *f = fopen(info, "re");
        if (f) { if (fscanf(f, "pos: %lld", &pos) != 1) pos = 0; fclose(f); }
        snprintf(line, sizeof line, "%d %d %llu %lld %lld\n", pid, fd, (unsigned long long)st.st_ino, (long long)st.st_size, pos);
        send_text(s, line);
        count++;
    }
    closedir(d);
}

static void give_file(int s, int pid, int fd, unsigned long long ino) {
    struct stat st;
    char link[64];
    if (pid <= 1 || fd < 0 || !audio_fd(pid, fd, &st, link) || (unsigned long long)st.st_ino != ino) { send_text(s, "gone\n"); return; }
    // 重新打开一份，读的位置和播放器互不影响
    int f = open(link, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    struct stat now;
    if (f < 0 || fstat(f, &now) || now.st_ino != st.st_ino || !S_ISREG(now.st_mode)) { if (f >= 0) close(f); send_text(s, "denied\n"); return; }
    char c[CMSG_SPACE(sizeof(int))] = {0}, ok[] = "ok\n";
    struct iovec v = {ok, 3};
    struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1, .msg_control = c, .msg_controllen = sizeof c};
    struct cmsghdr *h = CMSG_FIRSTHDR(&m);
    h->cmsg_level = SOL_SOCKET;
    h->cmsg_type = SCM_RIGHTS;
    h->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(h), &f, sizeof f);
    sendmsg(s, &m, MSG_NOSIGNAL);
    close(f);
}

static pid_t bridge_pid = 0;

static void reap_bridge(int kill_old) {
    if (bridge_pid <= 0) return;
    if (waitpid(bridge_pid, NULL, WNOHANG) > 0) {
        bridge_pid = 0;
        return;
    }
    if (kill_old) {
        kill(bridge_pid, SIGTERM);
        for (int i = 0; i < 20; i++) {
            if (waitpid(bridge_pid, NULL, WNOHANG) > 0) {
                bridge_pid = 0;
                return;
            }
            struct timespec ts = {0, 20000000};
            nanosleep(&ts, NULL);
        }
        kill(bridge_pid, SIGKILL);
        waitpid(bridge_pid, NULL, 0);
        bridge_pid = 0;
    }
}

static void spatial_bridge(int s) {
    reap_bridge(1);
    pid_t p = fork();
    if (p < 0) return;
    if (p == 0) {
        struct timeval z = {0, 0};
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &z, sizeof z);
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &z, sizeof z);
        int devnull = open("/dev/null", O_RDWR);
        dup2(s, STDIN_FILENO);
        dup2(s, STDOUT_FILENO);
        if (devnull >= 0) {
            dup2(devnull, STDERR_FILENO);
            close(devnull);
        }
        close(s);
        char cp[512];
        snprintf(cp, sizeof cp, "CLASSPATH=%s", dex);
        char *argv[] = {APP_PROCESS, "/system/bin", "org.lunaris.dolby.info.SpatialBridge", NULL};
        extern char **environ;
        char *env[64];
        int n = 0;
        for (char **e = environ; *e && n < 62; e++) if (strncmp(*e, "CLASSPATH=", 10)) env[n++] = *e;
        env[n++] = cp;
        env[n] = NULL;
        execve(argv[0], argv, env);
        _exit(127);
    }
    bridge_pid = p;
}

static void quiet(int s, unsigned uid) {
    char cp[512], id[16];
    snprintf(cp, sizeof cp, "CLASSPATH=%s", dex);
    snprintf(id, sizeof id, "%u", uid);
    char *argv[] = {APP_PROCESS, "/system/bin", "org.lunaris.dolby.info.QuietChannel", id, NULL};
    extern char **environ;
    char *env[64];
    int n = 0;
    for (char **e = environ; *e && n < 62; e++) if (strncmp(*e, "CLASSPATH=", 10)) env[n++] = *e;
    env[n++] = cp;
    env[n] = NULL;
    size_t len;
    char *b = run(argv, env, &len, 8000);
    if (b) send_all(s, b, len);
    free(b);
}

static void prop_get(const char *k, char *out, size_t n) {
    if (!n) return;
    out[0] = 0;
#ifdef __ANDROID__
    char v[PROP_VALUE_MAX] = "";
    __system_property_get(k, v);
    snprintf(out, n, "%s", v);
#else
    const char *pf = getenv("PROP_FILE");
    if (!pf) return;
    FILE *f = fopen(pf, "re");
    if (!f) return;
    char line[256];
    size_t kl = strlen(k);
    while (fgets(line, sizeof line, f)) {
        if (!strncmp(line, k, kl) && line[kl] == '=') {
            char *v = line + kl + 1;
            char *nl = strpbrk(v, "\r\n");
            if (nl) *nl = 0;
            snprintf(out, n, "%s", v);
        }
    }
    fclose(f);
#endif
}

static void prop_set(const char *k, const char *v) {
    char *argv[] = {SETPROP, (char *)k, (char *)v, NULL};
    size_t len;
    char *b = run(argv, NULL, &len, 3000);
    free(b);
}

// 原子更新模块 config.conf 里的单个键值（保留其余行与注释）
static void save_conf(const char *key, const char *val) {
    FILE *in = fopen(MODULE_CONF, "re");
    if (!in) return;
    char tmp[512];
    snprintf(tmp, sizeof tmp, "%s.tmp", MODULE_CONF);
    int fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
    if (fd < 0) { fclose(in); return; }
    FILE *out = fdopen(fd, "w");
    if (!out) { close(fd); unlink(tmp); fclose(in); return; }
    char line[1024];
    size_t kl = strlen(key);
    int replaced = 0, ok = 1;
    while (fgets(line, sizeof line, in)) {
        if (!strncmp(line, key, kl) && line[kl] == '=') {
            if (!replaced && fprintf(out, "%s=%s\n", key, val) < 0) ok = 0;
            replaced = 1;
        } else if (fputs(line, out) == EOF) {
            ok = 0;
        }
    }
    if (!replaced && fprintf(out, "%s=%s\n", key, val) < 0) ok = 0;
    if (fflush(out) || fsync(fileno(out))) ok = 0;
    fclose(out);
    fclose(in);
    if (ok) {
        chmod(tmp, 0644);
        if (rename(tmp, MODULE_CONF)) unlink(tmp);
    } else {
        unlink(tmp);
    }
}

static void ac4cfg(int s) {
    char v[96];
    prop_get("debug.mio.dolby.ac4ims", v, sizeof v);
    int ims = (v[0] == '1' && !v[1]) ? 1 : 0;
    prop_get("debug.mio.dolby.ac4tune", v, sizeof v);
    int tune = (v[0] >= '1' && v[0] <= '3' && !v[1]) ? (v[0] - '0') : 0;
    prop_get("debug.mio.dolby.ac4mc", v, sizeof v);
    int mc = !strcmp(v, "12") ? 1 : 0;
    char out[48];
    snprintf(out, sizeof out, "ac4cfg %d %d %d\n", ims, tune, mc);
    send_text(s, out);
}

// 头部模型：交给模块的 hrir.sh 做，这里只认固定的参数
static void hrircfg(int s) {
    char *argv[] = {SH, HRIR_SH, "status", NULL};
    size_t len;
    char *b = run(argv, NULL, &len, 5000);
    int want, now;
    char out[32];
    if (b && sscanf(b, "hrircfg %d %d", &want, &now) == 2 && want >= 0 && want <= 3 && now >= 0 && now <= 3)
        snprintf(out, sizeof out, "hrircfg %d %d\n", want, now);
    else
        snprintf(out, sizeof out, "hrircfg ? ?\n");
    free(b);
    send_text(s, out);
}

static void set_hrir(int s, const char *v) {
    char *argv[] = {SH, HRIR_SH, (char *)v, NULL};
    size_t len;
    char *b = run(argv, NULL, &len, 5000);
    char want[16];
    snprintf(want, sizeof want, "HRIR %s ok", v);
    int ok = b && strstr(b, want);
    free(b);
    if (ok) save_conf("HRIR", v);
    send_text(s, ok ? "ok\n" : "fail\n");
}

static void serve(int s) {
    struct ucred who;
    socklen_t wl = sizeof who;
    struct stat st;
    if (getsockopt(s, SOL_SOCKET, SO_PEERCRED, &who, &wl) || stat(APP_DATA, &st) || who.uid != st.st_uid) return;
    struct timeval t = {3, 0};
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, &t, sizeof t);
    setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, &t, sizeof t);
    char q[80];
    size_t n = 0;
    while (n < sizeof q - 1) {
        ssize_t k = recv(s, q + n, sizeof q - 1 - n, 0);
        if (k <= 0) return;
        n += (size_t)k;
        if (memchr(q, '\n', n)) break;
    }
    q[n] = 0;
    char *e = strchr(q, '\n');
    if (!e) return;
    *e = 0;
    int pid, fd;
    unsigned long long ino;
    char end;
    if (!strcmp(q, "flinger")) send_dump(s, "media.audio_flinger");
    else if (!strcmp(q, "codecs")) codecs(s);
    else if (!strcmp(q, "extractor")) extractor(s);
    else if (!strcmp(q, "bluetooth")) bluetooth(s);
    else if (!strcmp(q, "player")) player(s);
    else if (!strcmp(q, "ac4")) ac4(s);
    else if (!strcmp(q, "ac4cfg")) ac4cfg(s);
    else if (!strcmp(q, "set_ac4ims 0") || !strcmp(q, "set_ac4ims 1")) {
        prop_set("debug.mio.dolby.ac4ims", q + 11);
        save_conf("AC4_IMS", q + 11);
        send_text(s, "ok\n");
    } else if (!strncmp(q, "set_ac4tune ", 12) && q[12] >= '0' && q[12] <= '3' && !q[13]) {
        prop_set("debug.mio.dolby.ac4tune", q + 12);
        save_conf("AC4_TUNE", q + 12);
        send_text(s, "ok\n");
    } else if (!strcmp(q, "hrircfg")) hrircfg(s);
    else if (!strncmp(q, "set_hrir ", 9) && q[9] >= '0' && q[9] <= '3' && !q[10]) set_hrir(s, q + 9);
    else if (!strcmp(q, "spatial")) spatial(s);
    else if (!strcmp(q, "headpose")) headpose(s);
    else if (!strcmp(q, "spatial_bridge")) spatial_bridge(s);
    else if (!strcmp(q, "quiet")) quiet(s, who.uid);
    else if (sscanf(q, "files %d%c", &pid, &end) == 1) {
        list_files(s, pid);
        list_files(s, service_pid("media"));
        list_files(s, service_pid("mediaextractor"));
    } else if (sscanf(q, "open %d %d %llu%c", &pid, &fd, &ino, &end) == 3) give_file(s, pid, fd, ino);
}

int main(int argc, char **argv) {
    dex = argc > 1 ? argv[1] : "/dev/null";
    signal(SIGPIPE, SIG_IGN);
    umask(077);
    int l = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    size_t n = strlen(SOCKET_NAME);
    memcpy(a.sun_path + 1, SOCKET_NAME, n);       // 第一个字节是 0：抽象名字，不建文件
    if (l < 0 || bind(l, (struct sockaddr *)&a, (socklen_t)(offsetof(struct sockaddr_un, sun_path) + 1 + n)) || listen(l, 4)) {
        perror("socket");
        return 1;
    }
    for (;;) {
        reap_bridge(0);
        int s = accept4(l, NULL, NULL, SOCK_CLOEXEC);
        if (s < 0) {
            if (errno == EINTR || errno == ECONNABORTED) continue;
            perror("accept");
            return 1;
        }
        serve(s);
        close(s);
    }
}
