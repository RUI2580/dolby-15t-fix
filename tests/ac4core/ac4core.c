// 在手机上直接调杜比 AC4 核心（dlb_ac4dec_v2_*），不经过系统解码服务；只在 /data/local/tmp 里跑，不改系统。
// 自己把解码库装进内存（照 mkldr.py 在电脑上解好的装载表做重定位），不走系统动态链接器：
// 库依赖的 libcodec2、libstagefright 等一概不加载，只接 libc/libm/libdl/liblog/libc++；用不到的外部函数指向“陷阱”，
// 真被调到就报名字退出。库的构造函数不跑。调用顺序和默认参数照一加外层 ac4dec_wrapper_open/addbytes/decode 反汇编还原。
//
// 用法：ac4core <解码库.so> <装载表.ldr> <帧文件> [键=值 …]
//   帧文件：DecProbe dump 导出的 [4 字节小端长度][一帧]…
//   max=0x6ff   核心打开时的“最多输出”配置（查询结构第 2 个字段；一加默认 0x3ff，索尼 0x2ff）
//   q0= q8= q18=  查询结构里另外几个没弄清含义的字段（默认 1、1、1）
//   endp=0x600  输出声道配置（dec_set_output_channel_config；0x200 立体声、0x600 5.1、0x800 7.1 …）
//   ch=6        输出缓冲的声道数     type=4  样本格式（4 = 16 位整数，外层就用这个）
//   ajoc=0      dec_set_ajoc_core_decode   mode= pres=  节目版本选择的模式、编号（默认照外层：1、自动）
//   raw=1       不经分帧器，自己去掉同步头直接喂（默认照外层走分帧器）
//   n=0 skip=20 最多解多少帧（0 = 全部）、统计音量时跳过开头多少帧
//   wav=路径    把输出存成 WAV        probe=1  最后试调几个查询函数（可能崩，放在最后）
//   trl=-18 drct=-14   目标响度、DRC 目标（外层运行时 setParam 的 dvlo、drc）
//   ieq=6 ieqp=0 angle=10   DAP 参数：IEQ 强度、IEQ 档位、扬声器角度（外层运行时的值）
//   sw=1 endp2=0x210   解完第 sw 次后把输出配置换成 endp2（模拟播放中切换）
//   cfg=4       前 4 次解码后各打一行：核心报告的输入节目类型（0 对象、8 / 10 IMS，其它是普通声道）和全景声标志
//   reapply=1   解完第 1 次后把外层那几项设置原样再设一遍（外层发现节目类型变了就会这样做），配 wav= 比对输出有没有变
// 只打印数字，不打印文件名。
#define _GNU_SOURCE
#include <dlfcn.h>
#include <elf.h>
#include <fcntl.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define NTRAP 512
#define T_RELR 0xFFFF

// 陷阱：每个 16 字节（bti c; mov w0,#序号; b trap_hit; nop）
void trap_hit(int i) __attribute__((used, visibility("hidden")));
__asm__(".text\n.balign 16\n.globl trap_table\n.hidden trap_table\ntrap_table:\n"
        ".set ti, 0\n.rept 512\nhint #34\nmov w0, #ti\nb trap_hit\nnop\n.set ti, ti + 1\n.endr\n");
extern char trap_table[];

static char **NAMES;
static int NNAMES;

void trap_hit(int i) {
    fprintf(stdout, "\n核心调用了没装上的外部函数：%s，停止\n", i < NNAMES ? NAMES[i] : "?");
    fflush(stdout);
    _exit(3);
}

static void die(const char *m) {
    fprintf(stdout, "出错：%s\n", m);
    fflush(stdout);
    exit(2);
}

static uint8_t *readall(const char *p, size_t *n) {
    FILE *f = fopen(p, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long k = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *b = malloc(k + 1);
    if (fread(b, 1, k, f) != (size_t)k) die("读文件不完整");
    fclose(f);
    *n = k;
    return b;
}

// ---------- 装载 ----------
static uint8_t *load_elf(const char *path) {
    size_t pg = sysconf(_SC_PAGESIZE);
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) die("打不开解码库");
    Elf64_Ehdr eh;
    if (pread(fd, &eh, sizeof eh, 0) != sizeof eh || memcmp(eh.e_ident, ELFMAG, 4)) die("不是 ELF");
    Elf64_Phdr ph[64];
    if (eh.e_phnum > 64) die("程序头太多");
    pread(fd, ph, eh.e_phnum * sizeof(Elf64_Phdr), eh.e_phoff);
    uint64_t hi = 0;
    for (int i = 0; i < eh.e_phnum; i++)
        if (ph[i].p_type == PT_LOAD) {
            uint64_t e = (ph[i].p_vaddr + ph[i].p_memsz + pg - 1) & ~(pg - 1);
            if (e > hi) hi = e;
            if ((ph[i].p_vaddr - ph[i].p_offset) % pg) die("段没按页对齐");
        }
    uint8_t *B = mmap(NULL, hi, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (B == MAP_FAILED) die("占地址失败");
    for (int i = 0; i < eh.e_phnum; i++) {
        Elf64_Phdr *p = &ph[i];
        if (p->p_type != PT_LOAD) continue;
        int prot = (p->p_flags & PF_R ? PROT_READ : 0) | (p->p_flags & PF_W ? PROT_WRITE : 0) |
                   (p->p_flags & PF_X ? PROT_EXEC : 0);
        uint64_t s = p->p_vaddr & ~(pg - 1), fe = p->p_vaddr + p->p_filesz, me = p->p_vaddr + p->p_memsz;
        uint64_t fpe = (fe + pg - 1) & ~(pg - 1), mpe = (me + pg - 1) & ~(pg - 1);
        if (p->p_filesz &&
            mmap(B + s, fpe - s, prot, MAP_PRIVATE | MAP_FIXED, fd, p->p_offset - (p->p_vaddr - s)) == MAP_FAILED)
            die("映射段失败");
        if (me > fe) {
            if (!(prot & PROT_WRITE)) die("只读段带 bss");
            if (fpe > fe && p->p_filesz) memset(B + fe, 0, fpe - fe);
            if (mpe > fpe && mmap(B + fpe, mpe - fpe, prot, MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0) == MAP_FAILED)
                die("映射 bss 失败");
        }
    }
    close(fd);
    return B;
}

typedef struct {
    char *name;
    uint64_t val;
} export_t;
static export_t *EXP;
static int NEXP;
static uint8_t WDEF[0x120], QDEF[0x20];

static void relocate(uint8_t *B, const char *ldr) {
    size_t n;
    uint8_t *d = readall(ldr, &n), *p = d;
    if (!d || memcmp(d, "AC4L", 4)) die("装载表不对");
    uint32_t ver, nn, nr, ne;
    memcpy(&ver, p + 4, 4), memcpy(&nn, p + 8, 4), memcpy(&nr, p + 12, 4), memcpy(&ne, p + 16, 4);
    p += 20;
    memcpy(WDEF, p, 0x120), p += 0x120;
    memcpy(QDEF, p, 0x20), p += 0x20;
    if (nn > NTRAP) die("外部符号太多");
    NAMES = calloc(nn, sizeof(char *));
    NNAMES = nn;
    uint64_t *addr = calloc(nn, 8);
    const char *libs[] = {"libc.so", "libm.so", "libdl.so", "liblog.so", "libc++.so"};
    void *H[5];
    for (int i = 0; i < 5; i++) {
        H[i] = dlopen(libs[i], RTLD_NOW);
        if (!H[i]) fprintf(stdout, "注意：打不开 %s（%s）\n", libs[i], dlerror());
    }
    int got = 0, trap = 0, data = 0, weak = 0;
    for (uint32_t i = 0; i < nn; i++) {
        uint8_t kind = p[0];
        uint16_t len;
        memcpy(&len, p + 1, 2);
        NAMES[i] = strndup((char *)p + 3, len);
        p += 3 + len;
        void *a = NULL;
        for (int k = 0; k < 5 && !a; k++)
            if (H[k]) a = dlsym(H[k], NAMES[i]);
        if (a) {
            got++;
        } else if (kind & 2) {
            weak++;
        } else if (kind & 1) {
            a = calloc(1, 4096);
            data++;
        } else {
            a = trap_table + 16 * i;
            trap++;
        }
        addr[i] = (uint64_t)a;
    }
    for (uint32_t i = 0; i < nr; i++, p += 32) {
        uint64_t off, val;
        uint32_t typ;
        int32_t ni;
        int64_t add;
        memcpy(&off, p, 8), memcpy(&typ, p + 8, 4), memcpy(&ni, p + 12, 4), memcpy(&val, p + 16, 8), memcpy(&add, p + 24, 8);
        uint64_t *P = (uint64_t *)(B + off);
        if (typ == T_RELR) *P += (uint64_t)B;
        else if (typ == R_AARCH64_RELATIVE) *P = (uint64_t)B + add;
        else {
            uint64_t S = ni == -2 ? (uint64_t)B + val : addr[ni];
            *P = S + add;
        }
    }
    EXP = calloc(ne, sizeof(export_t));
    NEXP = ne;
    for (uint32_t i = 0; i < ne; i++) {
        uint16_t len;
        memcpy(&len, p, 2);
        EXP[i].name = strndup((char *)p + 2, len);
        memcpy(&EXP[i].val, p + 2 + len, 8);
        p += 10 + len;
    }
    fprintf(stdout, "装载：外部符号 %u 个，接上 %d，陷阱 %d，空数据 %d，弱引用置空 %d；重定位 %u 条\n", nn, got, trap, data,
            weak, nr);
    free(d);
}

// 跑库自己的构造函数（init_array）：反汇编看过，一加这版只有建锁、读 CPU 特性，只调 libc
static void run_init(uint8_t *B, int on) {
    Elf64_Ehdr *eh = (Elf64_Ehdr *)B;
    Elf64_Phdr *ph = (Elf64_Phdr *)(B + eh->e_phoff);
    for (int i = 0; i < eh->e_phnum; i++) {
        if (ph[i].p_type != PT_DYNAMIC) continue;
        uint64_t arr = 0, sz = 0;
        for (Elf64_Dyn *d = (Elf64_Dyn *)(B + ph[i].p_vaddr); d->d_tag != DT_NULL; d++) {
            if (d->d_tag == DT_INIT_ARRAY) arr = d->d_un.d_ptr;
            if (d->d_tag == DT_INIT_ARRAYSZ) sz = d->d_un.d_val;
            if (d->d_tag == DT_INIT && on) fprintf(stdout, "注意：库还有 DT_INIT，没跑\n");
        }
        if (!on || !arr) return;
        void (**f)(void) = (void (**)(void))(B + arr);
        for (uint64_t k = 0; k < sz / 8; k++) f[k]();
        fprintf(stdout, "构造函数跑了 %llu 个\n", (unsigned long long)(sz / 8));
    }
}

// 核心要先“登记”16 字节（一加 C2SoftAc4Dec::initDecoder 在 open 前调 dlb_sec_register_blob，名字在库里是 base64），
// 不登记就整段输出静音。这 16 字节来自杜比 AIDL 管理服务（getIntParam 0x42425f48/0x42425f4c）。
// 这里只在运行时从正在跑的系统进程内存里读（root，只读），放在内存里直接交给核心；不打印、不写文件。
//   svc：管理服务进程里 libdlbdsservice_dolby.so 的 .bss（getIntParam 就是从这里取）
//   codec：解码服务进程里 libcodec2_soft_ac4dec_dolby.so 登记后的副本（要系统解过一次 AC4）
#include <dirent.h>
static int blob_from(const char *lib, uint64_t off, uint8_t out[16]) {
    DIR *d = opendir("/proc");
    if (!d) return 0;
    struct dirent *e;
    int found = 0;
    while (!found && (e = readdir(d))) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        char p[64], ln[512];
        snprintf(p, sizeof p, "/proc/%s/maps", e->d_name);
        FILE *f = fopen(p, "r");
        if (!f) continue;
        unsigned long long start = 0, end, fo;
        char perm[8];
        int ok = 0;
        while (fgets(ln, sizeof ln, f))
            if (strstr(ln, lib) && sscanf(ln, "%llx-%llx %7s %llx", &start, &end, perm, &fo) == 4 && fo == 0) {
                ok = 1;
                break;
            }
        fclose(f);
        if (!ok) continue;
        snprintf(p, sizeof p, "/proc/%s/mem", e->d_name);
        int fd = open(p, O_RDONLY | O_CLOEXEC);
        if (fd < 0) continue;
        if (pread(fd, out, 16, start + off) == 16) found = 1;
        close(fd);
    }
    closedir(d);
    return found;
}
static int nonzero16(const uint8_t *b) {
    for (int i = 0; i < 16; i++)
        if (b[i]) return 1;
    return 0;
}

static uint8_t *BASE;
static void *fn(const char *name) {
    for (int i = 0; i < NEXP; i++)
        if (!strcmp(EXP[i].name, name)) return BASE + EXP[i].val;
    return NULL;
}
static void *need(const char *name) {
    void *f = fn(name);
    if (!f) {
        fprintf(stdout, "库里没有 %s\n", name);
        exit(2);
    }
    return f;
}

// ---------- 核心接口（签名按外层的调用方式推出来） ----------
typedef int (*f_qmem)(const void *q, uint64_t *out);
typedef int (*f_open)(void **h, const void *q, void *mem);
typedef int (*f_int)(void *h, int v);
typedef int (*f_ptr)(void *h, const void *p);
typedef int (*f_ts)(void *h, uint64_t ts);
typedef int (*f_feed)(void *h, const void *in, uint32_t flag);
typedef int (*f_dec)(void *h, void *scratch, void *buf, uint32_t *n);
typedef uint64_t (*f_get4)(void *h, void *a, void *b, void *c);
typedef uint64_t (*f_fqmem)(void);
typedef void *(*f_fopen)(void *mem);
typedef void (*f_fcfg)(void *fr, const void *cfg);
typedef int (*f_fget)(void *fr, const void *in, uint64_t *used, void *out);

typedef struct {
    uint32_t nchannel, pad;
    uint64_t nstride;
    uint32_t data_type, pad2;
    void **ppdata;
} dlb_buffer;

typedef struct {
    void *data;
    size_t size;
} dlb_oamd_buf;
typedef uint64_t (*f_oamd_sz)(void *h);
typedef void (*f_oamd_get)(void *h, dlb_oamd_buf *out);

static long opt(int argc, char **argv, const char *k, long def) {
    size_t n = strlen(k);
    for (int i = 4; i < argc; i++)
        if (!strncmp(argv[i], k, n) && argv[i][n] == '=') return strtol(argv[i] + n + 1, NULL, 0);
    return def;
}
static const char *opts(int argc, char **argv, const char *k) {
    size_t n = strlen(k);
    for (int i = 4; i < argc; i++)
        if (!strncmp(argv[i], k, n) && argv[i][n] == '=') return argv[i] + n + 1;
    return NULL;
}
static uint32_t rd32(const uint8_t *p) { uint32_t v; memcpy(&v, p, 4); return v; }
static void wr32(uint8_t *p, uint32_t v) { memcpy(p, &v, 4); }

static void db(char *o, double v) {
    if (v <= 1e-6) strcpy(o, "静音");
    else sprintf(o, "%.1f", 20 * log10(v));
}

static void wav_header(FILE *f, int ch, uint32_t frames, uint32_t mask) {
    uint32_t data = frames * ch * 2;
    uint8_t h[68] = {0};
    memcpy(h, "RIFF", 4), wr32(h + 4, 60 + data), memcpy(h + 8, "WAVEfmt ", 8), wr32(h + 16, 40);
    h[20] = 0xfe, h[21] = 0xff, h[22] = ch, wr32(h + 24, 48000), wr32(h + 28, 48000 * ch * 2), h[32] = ch * 2, h[34] = 16;
    h[36] = 22, h[38] = 16, wr32(h + 40, mask);
    static const uint8_t pcm_guid[16] = {1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71};
    memcpy(h + 44, pcm_guid, 16), memcpy(h + 60, "data", 4), wr32(h + 64, data);
    fseek(f, 0, SEEK_SET);
    fwrite(h, 1, 68, f);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (argc < 4) die("用法见源码开头");
    BASE = load_elf(argv[1]);
    relocate(BASE, argv[2]);
    run_init(BASE, opt(argc, argv, "init", 1));
    size_t flen;
    uint8_t *frames = readall(argv[3], &flen);
    if (!frames) die("读不到帧文件");

    f_qmem qmem = need("dlb_ac4dec_v2_query_mem");
    f_open dopen = need("dlb_ac4dec_v2_open");
    f_int set_mode = need("dlb_ac4dec_v2_presentation_selection_set_mode");
    f_ptr set_index = need("dlb_ac4dec_v2_presentation_selection_set_index");
    f_int set_out = need("dlb_ac4dec_v2_dec_set_output_channel_config");
    f_int set_mix = need("dlb_ac4dec_v2_dec_set_main_associate_mixing_preference");
    f_int set_de = need("dlb_ac4dec_v2_dec_set_dialog_enhancement_preference");
    f_int set_trl = need("dlb_ac4dec_v2_dec_set_target_reference_level");
    f_int set_drc = need("dlb_ac4dec_v2_dec_set_drc_enable");
    f_int set_lpde = need("dlb_ac4dec_v2_dec_set_loud_pres_de_enable");
    f_int set_drct = need("dlb_ac4dec_v2_dec_set_drc_target_reference_level");
    f_int set_lim = need("dlb_ac4dec_v2_dec_set_limiter_enable");
    f_int set_ajoc = need("dlb_ac4dec_v2_dec_set_ajoc_core_decode");
    f_ptr set_dap = need("dlb_ac4dec_v2_dec_set_dap_param");
    f_ts set_ts = need("dlb_ac4dec_v2_set_timestamp");
    f_feed feed = need("dlb_ac4dec_v2_feed");
    f_dec decode = need("dlb_ac4dec_v2_decode");
    f_fqmem fqmem = need("ac4framer_query_mem");
    f_fopen fopen_ = need("ac4framer_open");
    f_fcfg fcfg = need("ac4framer_configure");
    f_fget fget = need("ac4framer_get_frame");
    f_oamd_sz oamd_sz = fn("dlb_ac4dec_v2_dec_get_oamd_buffer_size");
    f_oamd_get oamd_get = fn("dlb_ac4dec_v2_dec_get_oamd_data");

    uint8_t *W = calloc(1, 0x200);  // 外层结构（照 ac4dec_wrapper_open 填）
    memcpy(W, WDEF, 0x120);
    uint8_t Q[0x20];
    memcpy(Q, QDEF, 0x20);
    wr32(Q + 0, opt(argc, argv, "q0", rd32(Q + 0)));
    wr32(Q + 4, opt(argc, argv, "max", rd32(Q + 4)));
    wr32(Q + 8, opt(argc, argv, "q8", rd32(Q + 8)));
    wr32(Q + 0x18, opt(argc, argv, "q18", rd32(Q + 0x18)));
    uint32_t endp = opt(argc, argv, "endp", rd32(W + 0x80));
    int ch = opt(argc, argv, "ch", 2), type = opt(argc, argv, "type", rd32(W + 0x108));
    int ajoc = opt(argc, argv, "ajoc", 0), raw = opt(argc, argv, "raw", 0);
    long nmax = opt(argc, argv, "n", 0), skip = opt(argc, argv, "skip", 20);
    wr32(W + 0x3c, opt(argc, argv, "mode", rd32(W + 0x3c)));
    wr32(W + 0x74, opt(argc, argv, "pres", rd32(W + 0x74)));
    wr32(W + 0x40, opt(argc, argv, "pk", rd32(W + 0x40)));  // 节目版本编号结构的第一个字段（外层填 1）
    int bps = type == 4 ? 2 : type == 7 ? 4 : type == 6 ? 8 : 0;
    if (!bps || ch < 1 || ch > 32) die("type 只能 4/6/7，ch 1~32");
    fprintf(stdout, "设置：查询 {%#x, 最多 %#x, %#x, %#x}；输出 %#x，缓冲 %d 声道，格式 %d，A-JOC 只解核心 %d，%s\n", rd32(Q),
            rd32(Q + 4), rd32(Q + 8), rd32(Q + 0x18), endp, ch, type, ajoc, raw ? "直接喂（不经分帧器）" : "经分帧器");

    // 登记 16 字节（见 blob_from 上面的说明）
    void (*reg)(const void *) = fn("ZGxiX3NlY19yZWdpc3Rlcl9ibG9iCg");
    const char *bs = opts(argc, argv, "blob");
    if (!bs) bs = "auto";
    uint8_t key[16] = {0};
    const char *from = "没取到";
    if (!strcmp(bs, "both")) {
        uint8_t k2[16] = {0};
        int a = blob_from("libdlbdsservice_dolby.so", 0x80730, key) && nonzero16(key);
        int b = blob_from("libcodec2_soft_ac4dec_dolby.so", 0x2f0c21, k2) && nonzero16(k2);
        fprintf(stdout, "16 字节：管理服务%s，解码服务%s，两处%s\n", a ? "取到" : "没取到", b ? "取到" : "没取到",
                a && b ? (memcmp(key, k2, 16) ? "不一致" : "一致") : "没法比");
        memset(k2, 0, 16);
        if (a) from = "管理服务";
    } else if (strcmp(bs, "none")) {
        if (strcmp(bs, "codec") && blob_from("libdlbdsservice_dolby.so", 0x80730, key) && nonzero16(key)) from = "管理服务";
        else if (strcmp(bs, "svc") && blob_from("libcodec2_soft_ac4dec_dolby.so", 0x2f0c21, key) && nonzero16(key))
            from = "解码服务";
        else memset(key, 0, 16);
    }
    if (!strcmp(bs, "none")) {
        fprintf(stdout, "不登记 16 字节\n");
    } else if (!reg) {
        fprintf(stdout, "库里没有登记函数\n");
    } else {
        reg(key);
        fprintf(stdout, "登记 16 字节：%s\n", from);
    }
    memset(key, 0, 16);

    uint64_t sz[2] = {0, 0};
    int rc = qmem(Q, sz);
    fprintf(stdout, "query_mem 返回 %d，内存 %llu + 临时 %llu 字节\n", rc, (unsigned long long)sz[0], (unsigned long long)sz[1]);
    if (rc) return 1;
    uint8_t *mem;
    if (posix_memalign((void **)&mem, 64, sz[0] + sz[1] + 64)) die("内存不够");
    memset(mem, 0, sz[0] + sz[1] + 64);
    void *scratch = mem + sz[0];
    *(void **)(W + 0x10) = scratch;
    *(void **)(W + 0x18) = mem;
    rc = dopen((void **)W, Q, mem);
    void *h = *(void **)W;
    fprintf(stdout, "open 返回 %d\n", rc);
    if (rc || !h) return 1;

    int r[12];
    // 外层运行时会再设的几个值（解码服务日志里的 setParam）：目标响度 dvlo、DRC 目标 drc、DAP 的 IEQ 强度/档位、扬声器角度
    wr32(W + 0x98, opt(argc, argv, "trl", (int32_t)rd32(W + 0x98)));
    wr32(W + 0x9c, opt(argc, argv, "drct", (int32_t)rd32(W + 0x9c)));
    wr32(W + 0xa0, opt(argc, argv, "ieq", rd32(W + 0xa0)));
    wr32(W + 0xa4, opt(argc, argv, "ieqp", rd32(W + 0xa4)));
    wr32(W + 0xa8, opt(argc, argv, "angle", rd32(W + 0xa8)));
    long swat = opt(argc, argv, "sw", 0);
    uint32_t endp2 = opt(argc, argv, "endp2", 0x200);
    fprintf(stdout, "目标响度 %d，DRC 目标 %d，IEQ 强度 %d 档位 %d，角度 %d\n", (int32_t)rd32(W + 0x98), (int32_t)rd32(W + 0x9c),
            (int32_t)rd32(W + 0xa0), (int32_t)rd32(W + 0xa4), (int32_t)rd32(W + 0xa8));
    r[0] = set_mode(h, rd32(W + 0x3c));
    r[1] = set_index(h, W + 0x40);
    r[2] = set_out(h, endp);
    r[3] = set_mix(h, rd32(W + 0x94));
    r[4] = set_de(h, 0);
    r[5] = set_trl(h, rd32(W + 0x98));
    r[6] = set_drc(h, 1);
    r[7] = set_lpde(h, 0);
    r[8] = set_drct(h, rd32(W + 0x9c));
    r[9] = set_lim(h, 1);
    r[10] = set_ajoc(h, ajoc);
    r[11] = set_dap(h, W + 0xa0);
    static const char *rn[] = {"选择模式", "选择编号", "输出声道配置", "主/伴音混合", "对白增强", "目标响度",
                               "DRC", "响度/对白", "DRC 目标", "限幅", "A-JOC 只解核心", "DAP 参数"};
    for (int i = 2; i < 12; i++)  // 前两个（节目版本选择）不返回值
        if (r[i]) fprintf(stdout, "设置“%s”返回 %d\n", rn[i], r[i]);

    // 没用过的节目版本偏好：pref=十六进制（最多 32 字节，核心读 20 字节），可配 mode=
    const char *pref = opts(argc, argv, "pref");
    if (pref) {
        uint8_t pb[32] = {0};
        for (int i = 0; i < 32 && pref[2 * i] && pref[2 * i + 1]; i++) {
            char t[3] = {pref[2 * i], pref[2 * i + 1], 0};
            pb[i] = strtol(t, NULL, 16);
        }
        f_ptr set_pref = need("dlb_ac4dec_v2_presentation_selection_set_preference");
        fprintf(stdout, "设置节目版本偏好返回 %d\n", set_pref(h, pb));
    }

    void *fr = NULL;
    if (!raw) {
        uint64_t fs = fqmem();
        void *fm = calloc(1, fs + 64);
        *(void **)(W + 0x20) = fm;
        fr = fopen_(fm);
        *(void **)(W + 0x8) = fr;
        fcfg(fr, W + 0xb0);
    }
    uint32_t pres = rd32(W + 0x74);  // 外层第一次 addbytes 时再设一次节目版本
    if (pres < 0x1ff || pres == 0xffff) {
        wr32(W + 0x44, pres);
        set_index(h, W + 0x40);
    }

    int16_t *out = calloc(8192 * ch, 8);
    void **pp = calloc(ch, sizeof(void *));
    for (int c = 0; c < ch; c++) pp[c] = (uint8_t *)out + c * bps;
    dlb_buffer buf = {.nchannel = ch, .nstride = ch, .data_type = type, .ppdata = pp};

    const char *wavp = opts(argc, argv, "wav");
    FILE *wav = wavp ? fopen(wavp, "wb") : NULL;
    if (wavp && !wav) die("写不了 WAV");
    if (wav) wav_header(wav, ch, 0, 0);
    uint32_t wavframes = 0;

    const char *oamdp = opts(argc, argv, "oamd");
    FILE *oamd_f = NULL;
    uint8_t *oamd_mem = NULL;
    size_t oamd_cap = 8192;
    long oamd_frames = 0, oamd_nonempty = 0;
    uint32_t oamd_min = ~0u, oamd_max = 0;
    uint64_t oamd_reported_sz = oamd_sz ? oamd_sz(h) : 0;
    if (oamdp) {
        if (!oamd_get) die("库里没有 dlb_ac4dec_v2_dec_get_oamd_data");
        if (oamd_reported_sz > oamd_cap) oamd_cap = (size_t)oamd_reported_sz;
        oamd_mem = calloc(1, oamd_cap);
        if (!oamd_mem) die("OAMD 内存不够");
        oamd_f = fopen(oamdp, "wb");
        if (!oamd_f) die("写不了 OAMD 文件");
    }

    double *sum = calloc(ch, sizeof(double)), *peak = calloc(ch, sizeof(double));
    long nfr = 0, ndec = 0, nerr = 0, counted = 0, nsamp = 0;
    uint32_t nmin = ~0u, nmaxs = 0;
    int firsterr = 0, firsterrat = -1;
    long dbg = opt(argc, argv, "dbg", 0);
    size_t pos = 0;
    while (pos + 4 <= flen && (!nmax || nfr < nmax)) {
        uint32_t len = rd32(frames + pos);
        uint8_t *d = frames + pos + 4;
        pos += 4 + len;
        if (pos > flen) break;
        nfr++;
        size_t off = 0;
        while (off < len) {
            int ready = 0;
            if (!raw) {
                struct {
                    const uint8_t *p;
                    uint64_t n;
                } in = {d + off, len - off};
                uint64_t used = 0;
                int g = fget(fr, &in, &used, W + 0xc0);
                wr32(W + 0xf8, rd32(W + 0xd0));
                set_ts(h, 0);
                if (g == 0) {
                    struct {
                        const void *p;
                        uint32_t n, z;
                    } f = {*(void **)(W + 0xc0), rd32(W + 0xc8), 0};
                    rc = feed(h, &f, rd32(W + 0xf8));
                    if (nfr <= dbg)
                        fprintf(stdout, "  帧 %ld：输入 %u 字节，分帧器 %d 用掉 %llu、出帧 %u 字节、标志 %#x，帧头 %02x%02x；feed %d\n", nfr,
                                len, g, (unsigned long long)used, f.n, rd32(W + 0xf8), f.p ? ((uint8_t *)f.p)[0] : 0,
                                f.p ? ((uint8_t *)f.p)[1] : 0, rc);
                    ready = 1;
                    off += used ? used : len - off;
                } else {
                    off = len;
                }
            } else {
                size_t hd = 0, n = len;
                if (len >= 4 && d[0] == 0xac && (d[1] == 0x40 || d[1] == 0x41)) {
                    n = d[2] << 8 | d[3];
                    hd = 4;
                    if (n == 0xffff && len >= 7) n = d[4] << 16 | d[5] << 8 | d[6], hd = 7;
                    if (hd + n > len) n = len - hd;
                }
                struct {
                    const void *p;
                    uint32_t n, z;
                } f = {d + hd, (uint32_t)n, 0};
                set_ts(h, 0);
                rc = feed(h, &f, 0);
                if (nfr <= dbg) fprintf(stdout, "  帧 %ld：去掉 %zu 字节头，喂 %zu 字节；feed %d\n", nfr, hd, n, rc);
                ready = 1;
                off = len;
            }
            if (!ready) continue;
            uint32_t ns = 0;
            rc = decode(h, scratch, &buf, &ns);
            ndec++;
            if (nfr <= dbg) fprintf(stdout, "  帧 %ld：decode %d，出 %u 点\n", nfr, rc, ns);
            if (rc) {
                if (!nerr++) firsterr = rc, firsterrat = nfr;
                continue;
            }
            if (swat && ndec == swat) {   // 解完第 swat 次后换输出声道配置（模拟播放中切换）
                int s2 = set_out(h, endp2);
                fprintf(stdout, "第 %ld 次解码后把输出配置换成 %#x，返回 %d\n", ndec, endp2, s2);
            }
            {
                static long cfgn = -1, reap = -1;
                if (cfgn < 0) cfgn = opt(argc, argv, "cfg", 0), reap = opt(argc, argv, "reapply", 0);
                if (cfgn && ndec <= cfgn) {
                    f_get4 ic = fn("dlb_ac4dec_v2_get_input_presentation_channel_config"), ai = fn("dlb_ac4dec_v2_dec_get_atmos_indicator_flag");
                    if (ic && ai)
                        fprintf(stdout, "  第 %ld 次解码：出 %u 点，输入节目类型 %#llx，全景声标志 %llu\n", ndec, ns,
                                (unsigned long long)(uint32_t)ic(h, 0, 0, 0), (unsigned long long)(uint32_t)ai(h, 0, 0, 0));
                }
                if (reap && ndec == reap) {
                    int r0 = set_de(h, 0), r1 = set_out(h, endp), r2 = set_mix(h, rd32(W + 0x94)), r3 = set_trl(h, rd32(W + 0x98)),
                        r4 = set_drct(h, rd32(W + 0x9c)), r5 = set_dap(h, W + 0xa0);
                    fprintf(stdout, "第 %ld 次解码后把设置原样再设一遍，返回 %d %d %d %d %d %d\n", ndec, r0, r1, r2, r3, r4, r5);
                }
            }
            if (ns > 8192) ns = 8192;
            if (ns < nmin) nmin = ns;
            if (ns > nmaxs) nmaxs = ns;
            nsamp += ns;
            if (wav) {
                fwrite(out, bps, (size_t)ns * ch, wav);
                wavframes += ns;
            }
            if (oamd_f) {
                dlb_oamd_buf ob = {oamd_mem, 0};
                oamd_get(h, &ob);
                if (ob.size > oamd_cap) {
                    fprintf(stdout, "警告：第 %ld 帧 OAMD 大小 %zu 超过缓冲 %zu，截断\n", ndec, ob.size, oamd_cap);
                    ob.size = oamd_cap;
                }
                uint32_t hdr[3] = {(uint32_t)ndec, ns, (uint32_t)ob.size};
                fwrite(hdr, 4, 3, oamd_f);
                if (ob.size) {
                    fwrite(oamd_mem, 1, ob.size, oamd_f);
                    oamd_nonempty++;
                    if (ob.size < oamd_min) oamd_min = (uint32_t)ob.size;
                    if (ob.size > oamd_max) oamd_max = (uint32_t)ob.size;
                }
                oamd_frames++;
            }
            if (nfr <= skip) continue;
            for (uint32_t k = 0; k < ns; k++)
                for (int c = 0; c < ch; c++) {
                    double v;
                    uint8_t *s = (uint8_t *)out + ((size_t)k * ch + c) * bps;
                    if (type == 4) v = *(int16_t *)s / 32768.0;
                    else if (type == 7) v = *(float *)s;
                    else v = *(double *)s;
                    sum[c] += v * v;
                    if (fabs(v) > peak[c]) peak[c] = fabs(v);
                }
            counted += ns;
        }
    }
    if (wav) {
        uint32_t mask = ch == 2 ? 0x3 : ch == 6 ? 0x3f : ch == 8 ? 0x63f : ch == 12 ? 0x2d63f : 0;
        wav_header(wav, ch, wavframes, mask);
        fclose(wav);
    }
    if (oamd_f) {
        fclose(oamd_f);
        free(oamd_mem);
        fprintf(stdout, "OAMD：记录 %ld 帧，非空 %ld 帧，大小 %u~%u 字节（缓冲报告 %#llx）\n",
                oamd_frames, oamd_nonempty, oamd_nonempty ? oamd_min : 0, oamd_max,
                (unsigned long long)oamd_reported_sz);
    }
    fprintf(stdout, "喂了 %ld 帧，解码 %ld 次，解码出错 %ld 次", nfr, ndec, nerr);
    if (nerr) fprintf(stdout, "（第一次在第 %d 帧，返回 %d）", firsterrat, firsterr);
    fprintf(stdout, "；每次出 %u~%u 个采样点，共 %.2f 秒\n", nmin == ~0u ? 0 : nmin, nmaxs, nsamp / 48000.0);
    if (counted) {
        fprintf(stdout, "统计 %.2f 秒，各声道音量（dBFS，均值/峰值）：", counted / 48000.0);
        for (int c = 0; c < ch; c++) {
            char a[16], b[16];
            db(a, sqrt(sum[c] / counted));
            db(b, peak[c]);
            fprintf(stdout, " %d:%s/%s", c, a, b);
        }
        fprintf(stdout, "\n");
    }
    if (opt(argc, argv, "sel", 1)) {  // 核心最后选了哪个节目版本、按什么声道输出（两个只读一个字段的查询）
        f_get4 ap = fn("dlb_ac4dec_v2_dec_get_active_presentation"), ac = fn("dlb_ac4dec_v2_dec_get_active_channel_config");
        if (ap && ac)
            fprintf(stdout, "核心选的节目版本 %#llx，实际输出配置 %#llx\n", (unsigned long long)(uint32_t)ap(h, 0, 0, 0),
                    (unsigned long long)(uint32_t)ac(h, 0, 0, 0));
    }
    long flag = opt(argc, argv, "flag", 0);  // 只看一眼核心里“16 字节验过了”的标志（一加 0x2f0c20、索尼 0x28ea10）
    if (flag) fprintf(stdout, "验证标志 [%#lx] = %u\n", flag, BASE[flag]);
    if (opt(argc, argv, "probe", 0)) {
        static const char *g[] = {"dlb_ac4dec_v2_get_input_presentation_channel_config",
                                  "dlb_ac4dec_v2_dec_get_active_channel_config",
                                  "dlb_ac4dec_v2_dec_get_active_presentation",
                                  "dlb_ac4dec_v2_dec_get_oamd_buffer_size",
                                  "dlb_ac4dec_v2_dec_get_latency",
                                  "dlb_ac4dec_v2_get_maximum_output_signals"};
        for (unsigned i = 0; i < sizeof g / sizeof *g; i++) {
            f_get4 f = fn(g[i]);
            if (!f) {
                fprintf(stdout, "  %s：这个库没有\n", g[i] + 14);
                continue;
            }
            uint32_t a[64] = {0}, b[64] = {0}, c[64] = {0};
            fprintf(stdout, "  %s：", g[i] + 14);
            fflush(stdout);
            uint64_t v = f(h, a, b, c);
            fprintf(stdout, "返回 %#llx；参数写回 %#x %#x %#x / %#x / %#x\n", (unsigned long long)v, a[0], a[1], a[2], b[0],
                    c[0]);
        }
    }
    return 0;
}
