/*
 * AC4 多声道与 7.1.4 全景声渲染补丁（libcodec2_soft_ac4dec_dolby.so）：
 *   - 6 / 8 声道沿用 fix10 逻辑，交给系统自带空间音频或下游；
 *   - 12 声道（debug.mio.dolby.ac4mc=12[f]）：以对象模式打开解码核心（max=0x2fff,
 *     endp=0x2f00, params[2]=0），在每帧解码后读取 OAMD 元数据并按 Dolby 房间盒
 *     恒功率模型（Q14 纯整数 + 样本级线性渐变 + 软限幅）混合到 7.1.4（0x2d63f）；
 *     第一帧就看出没有对象（如 IMS，OAMD 只有 L/R 床）时，这首只交前左右 2 声道；
 *     debug.mio.dolby.ac4ims=1 时仍交 12 声道（L/R 在前左右），交给系统空间音频渲染；
 *     debug.mio.dolby.ac4tune=1..3 时仅对没有对象的 AC4（IMS）在软限幅前施加双级 Q28 Biquad 调音（播放中可实时切换），有对象的 A-JOC 不调音。
 *
 * 编译约束：-Os -mgeneral-regs-only -ffreestanding，全部放入 0x2e25c0..0x2e4000
 * 之间共 6720 字节的代码段末尾空白，零重定位、零 .data/.bss。
 */
#include <stddef.h>
#include <stdint.h>

#ifndef LOCAL
#define LOCAL __attribute__((visibility("hidden")))
#endif

extern LOCAL int sys_prop_get(const char *name, char *value);
extern LOCAL int log_print(int prio, const char *tag, const char *fmt, ...);
extern LOCAL int32_t orig_query_mem(int32_t *params, size_t *out);
extern LOCAL int32_t orig_decode(void *h, void *dyn, void *io_buf, uint32_t *ns_out);
extern LOCAL void orig_get_oamd(void *h, void *oamd_out);
extern LOCAL int32_t orig_processac4output(void *client, void *exec, void *out_pcm);
extern LOCAL void *client_open(void *client, char *ext);
extern LOCAL void client_close(void *client, char *ext, void *exec);
extern void *memcpy(void *dst, const void *src, size_t n);
extern void *memset(void *dst, int c, size_t n);

#define EXT_CH      0x3c
#define BASE_FRAMER 0x20
#define BASE_ENDP   0x80
#define BASE_CH     0x110
#define DEF_MAX(ch) ((ch) == 12 ? 0x2fff : ((ch) << 8 | 0xff))
#define DEF_EP(ch)  ((ch) == 12 ? 0x2f00 : ((ch) << 8))
#define C2_EXT      0x148
#define C2_CLIENT   0x150
#define C2_EXEC     0x158
#define EXEC_WRAP   0x48
#define CL_CHANGED  0x8
#define CL_SKIP     0xc
#define CL_FADE     0x10
#define EXT_OUTCFG  0x24
#define EXT_STATE   0x44
#define EXT_OUT_CH  0x38          /* 外层把这帧的声道数抄到这里，C2 拿它和上一帧比，变了才告诉播放器 */
#define SETTLE      12
#define TAG         "DolbyFix"

#define MAX_OBJ     24
#define MAX_SPK     12
#define MAX_SAMP    2230
#define OAMD_CAP    2368

struct mc { int ch, force, endp, max; };

struct dlb_buf {
    int32_t  nch;
    int32_t  pad0;
    size_t   nstride;
    int32_t  data_type;
    int32_t  pad1;
    int16_t **ppdata;
};

struct oamd_desc {
    void   *data;
    size_t  size;
};

struct active_pair {
    uint8_t  obj, spk;
    uint16_t pad;
    int32_t  g1;
    int32_t  g_q20, step_q20;
};

struct render_ctx {
    uint32_t has_prev;
    uint32_t prev_oc;
    uint32_t out_ch;          /* 0 还没定；第一帧解完定成 2（没有对象，如 IMS）或 12，之后不变 */
    uint32_t has_obj;         /* 0 没有对象（IMS，可受 ac4tune 调音）；1 有对象（A-JOC，不调音） */
    uint32_t tune_mode;       /* 当前调音档位：0 关 / 1 清澈均衡 / 2 对齐动态EQ / 3 高响厚实 */
    uint32_t tune_cnt;        /* 每 SETTLE 帧重读一次 debug.mio.dolby.ac4tune */
    int8_t   prev_bed[MAX_OBJ];
    int64_t  eq_z[2][2][2];   /* 仅对 IMS 前左右 2 声道滤波：2 声道 × 2 级 Biquad 状态 (z1, z2, Q40) */
    int16_t *obj_ptrs[MAX_OBJ];
    uint8_t  oamd_buf[OAMD_CAP];
    int32_t  prev_g[MAX_OBJ][MAX_SPK];
    int32_t  cur_g[MAX_OBJ][MAX_SPK];
    struct active_pair pairs[MAX_OBJ * MAX_SPK];
    int16_t  obj_pcm[MAX_SAMP * MAX_OBJ];
    int16_t  out_pcm[MAX_SAMP * MAX_SPK];
};

static int hex(const char **p, int *out)
{
    const char *s = *p;
    int v = 0, n = 0;
    for (;; s++, n++) {
        unsigned c = (unsigned char)*s;
        unsigned d = c - '0';
        if (d > 9u) {
            d = (c | 0x20u) - 'a';
            if (d > 5u) break;
            d += 10u;
        }
        if (n == 4) return 0;
        v = (v << 4) | (int)d;
    }
    if (!n) return 0;
    *p = s;
    *out = v;
    return 1;
}

static int ok_max(int v)
{
    uint32_t hi = (uint32_t)v >> 8;
    return (v & 0xff) == 0xff && (hi == 0x2f || (hi < 9 && ((0x14cu >> hi) & 1u)));
}

static void def_cfg(int n, int *endp, int *max)
{
    *endp = DEF_EP(n);
    *max = DEF_MAX(n);
}

static int read_mc(struct mc *m)
{
    char v[92];
    if (sys_prop_get("debug.mio.dolby.ac4mc", v) <= 0)
        return 0;
    const char *s = v;
    if (s[0] == '1' && s[1] == '2') {
        m->ch = 12;
        s += 2;
    } else if (*s == '6' || *s == '8') {
        m->ch = *s++ - '0';
    } else {
        return 0;
    }
    m->force = (*s == 'f');
    s += m->force;
    def_cfg(m->ch, &m->endp, &m->max);
    if (*s == ',') {
        s++;
        if (!hex(&s, &m->endp) || !m->endp)
            return 0;
        if (*s == ',') {
            s++;
            if (!hex(&s, &m->max) || !ok_max(m->max))
                return 0;
        }
    }
    return *s == 0;
}

static __attribute__((noinline)) int prop_char(const char *name)
{
    char v[92];
    return sys_prop_get(name, v) == 1 ? (unsigned char)v[0] : 0;
}

static int spat_headphone(void)
{
    int c = prop_char("debug.mio.dolby.spat");
    return c == '1' || c == '2';
}

/* 没有对象的 AC4（IMS）也交给空间音频：debug.mio.dolby.ac4ims=1（config.conf 的 AC4_IMS） */
static int ims_spatial(void)
{
    return prop_char("debug.mio.dolby.ac4ims") == '1';
}

/* AC4 调音档位（实时生效）：0 关 / 1 温和厚实 / 2 贴近杜比耳机 / 3 浓郁厚重 */
static uint32_t read_tune(void)
{
    int c = prop_char("debug.mio.dolby.ac4tune");
    return (c >= '1' && c <= '3') ? (uint32_t)(c - '0') : 0u;
}

LOCAL int32_t ac4_out_channels(void)
{
    struct mc m;
    if (!read_mc(&m) || (!m.force && !spat_headphone()))
        return 2;
    return m.ch;
}

static int valid_ch(int32_t n)
{
    return n == 6 || n == 8 || n == 12;
}

static int bad_ptr(const void *p)
{
    return !p || ((uintptr_t)p & 7u);
}

static int chosen(const char *ext)
{
    if (bad_ptr(ext))
        return 0;
    int32_t n = *(const int32_t *)(ext + EXT_CH);
    return valid_ch(n) ? n : 0;
}

static void pick(int n, int *endp, int *max)
{
    struct mc m;
    if (read_mc(&m) && m.ch == n) {
        *endp = m.endp;
        *max = m.max;
    } else {
        def_cfg(n, endp, max);
    }
}

static void reserve_ctx(size_t *out)
{
    size_t end = (out[0] + out[1] + 15u) & ~(size_t)15u;
    out[1] = (end - out[0]) + sizeof(struct render_ctx);
}

static struct render_ctx *get_ctx(char *wrap)
{
    char *fb = *(char **)(wrap + BASE_FRAMER);
    return fb ? (struct render_ctx *)(fb - sizeof(struct render_ctx)) : 0;
}

static int setup_params(int32_t *params, const char *ext, int *endp, int *max)
{
    int n = chosen(ext);
    if (n) {
        pick(n, endp, max);
        params[1] = *max;
        if (n == 12)
            params[2] = 0;
    }
    return n;
}

LOCAL int32_t qm_common(int32_t *params, size_t *out, const char *ext, char *base, int is_qm)
{
    int endp, max;
    int n = setup_params(params, ext, &endp, &max);
    if (n && base) {
        *(int32_t *)(base + BASE_CH) = n;
        *(int32_t *)(base + BASE_ENDP) = endp;
        log_print(4, TAG, "AC4 multichannel: %d ch, output 0x%x, max 0x%x", n, endp, max);
    }
    int32_t r = orig_query_mem(params, out);
    if (n == 12) {
        if (r == 0)
            reserve_ctx(out);
        if (is_qm)
            params[1] = 0x8ff;
    }
    return r;
}

LOCAL int32_t ep_body(int32_t n)
{
    int endp, max;
    pick(n, &endp, &max);
    log_print(4, TAG, "AC4 multichannel: output 0x%x for %d ch", endp, n);
    return endp;
}

LOCAL void pc_body(char *self)
{
    if (!self)
        return;
    char *ext = *(char **)(self + C2_EXT);
    char *client = *(char **)(self + C2_CLIENT);
    char *exec = *(char **)(self + C2_EXEC);
    if (!client || bad_ptr(ext) || bad_ptr(exec))
        return;
    char *wrap = *(char **)(exec + EXEC_WRAP);
    if (bad_ptr(wrap))
        return;
    int cur = *(int32_t *)(wrap + BASE_CH);
    int want = ac4_out_channels();
    uint32_t *st = (uint32_t *)(ext + EXT_STATE);
    if (want == cur) {
        *st = 0;
        return;
    }
    uint32_t n = (int)(*st & 0xff) == want ? (*st >> 8) + 1 : 1;
    if (n < SETTLE) {
        *st = (uint32_t)want | n << 8;
        return;
    }
    *st = 0;
    int got = want;
    *(int32_t *)(ext + EXT_CH) = want;
    client_close(client, ext, exec);
    void *e = 0;
    for (int t = 0; t < 2 && !e; t++) {
        if (t) {
            got = cur;
            *(int32_t *)(ext + EXT_CH) = cur;
        }
        e = client_open(client, ext);
    }
    *(void **)(self + C2_EXEC) = e;
    if (e) {
        client[CL_CHANGED] = 1;
        *(int32_t *)(ext + EXT_OUTCFG) = 1;
    }
    log_print(4, TAG, "AC4 multichannel: switch %d -> %d ch, now %d", cur, want, e ? got : 0);
}

/* ---------- OAMD 位流读取与 7.1.4 Q14 恒功率渲染 ---------- */

/* Q15 cos(i * pi / 64), i = 0..32 (末尾多一个 0 供 u=32768 免分支插值) */
static const uint16_t cos_q15[34] = {
    32768, 32729, 32610, 32413, 32138, 31786, 31357, 30853,
    30274, 29622, 28899, 28106, 27246, 26320, 25330, 24279,
    23170, 22006, 20788, 19520, 18205, 16846, 15447, 14010,
    12540, 11039,  9512,  7962,  6393,  4808,  3212,  1608, 0, 0
};

/* gain_code 0..62 -> Q12 线性增益 (0..14: +15..+1dB; 15..62: -1..-48dB) */
static const uint16_t gain_q12[63] = {
    23033, 20529, 18296, 16306, 14533, 12953, 11544, 10289,
     9170,  8173,  7284,  6492,  5786,  5157,  4596,  3651,
     3254,  2900,  2585,  2304,  2053,  1830,  1631,  1453,
     1295,  1154,  1029,   917,   817,   728,   649,   579,
      516,   460,   410,   365,   325,   290,   258,   230,
      205,   183,   163,   145,   130,   115,   103,    92,
       82,    73,    65,    58,    52,    46,    41,    37,
       33,    29,    26,    23,    21,    18,    16
};

static const uint16_t ramp_ext[16] = {
    32, 64, 128, 256, 320, 480, 1000, 1001,
    1024, 1600, 1601, 1602, 1920, 2000, 2002, 2048
};

struct br {
    const uint8_t *p;
    uint32_t pos, end;
};

static __attribute__((noinline)) uint32_t br_read(struct br *b, uint32_t n)
{
    if (b->pos + n > b->end) {
        b->pos = b->end;
        return 0;
    }
    uint32_t v = 0;
    while (n--) {
        v = (v << 1) | ((b->p[b->pos >> 3] >> (7 - (b->pos & 7))) & 1u);
        b->pos++;
    }
    return v;
}

static inline void br_opt(struct br *b, uint32_t want, uint32_t n)
{
    if (br_read(b, 1) == want)
        (void)br_read(b, n);
}

static uint32_t br_var(struct br *b, uint32_t k)
{
    uint32_t v = 0;
    for (;;) {
        v += br_read(b, k);
        if (!br_read(b, 1))
            return v;
        v = (v + 1u) << k;
    }
}

static uint32_t br_cnt(struct br *b)
{
    uint32_t v = br_read(b, 5);
    return v == 31 ? v + br_read(b, 7) : v;
}

static int32_t clamp_u15(int32_t v)
{
    return v < 0 ? 0 : (v > 32768 ? 32768 : v);
}

static int32_t cos_u15(int32_t u)
{
    int idx = u >> 10;
    int32_t a = cos_q15[idx];
    return a - (((a - (int32_t)cos_q15[idx + 1]) * (u & 1023) + 512) >> 10);
}

static __attribute__((noinline)) uint32_t cs_u15(int32_t u)
{
    return (uint32_t)cos_u15(u) | ((uint32_t)cos_u15(32768 - u) << 16);
}

static uint32_t isqrt32(uint32_t v)
{
    uint32_t r = 0, bit = 1u << 30;
    while (bit > v) bit >>= 2;
    while (bit) {
        if (v >= r + bit) {
            v -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    return r;
}

/* x, y, z 为 Q15 ([0..32768] 对应 [0..1]); 输出 Q14 到 g[12] */
static __attribute__((noinline)) void pan_point_q14(int32_t x, int32_t y, int32_t z, int elev_en, int32_t g[12])
{
    memset(g, 0, 48);
    x = clamp_u15(x);
    y = clamp_u15(y);
    uint32_t cz = cs_u15(elev_en ? clamp_u15(z) : 0);
    int32_t g_ear = (int32_t)(cz & 0xffffu);
    int32_t g_top = (int32_t)(cz >> 16);
    uint32_t cx = cs_u15(x);
    int32_t gl = (int32_t)(cx & 0xffffu), gr = (int32_t)(cx >> 16);

    if (g_top > 0) {
        uint32_t ct = cs_u15(clamp_u15((y - 8192) << 1));
        int32_t tf = (int32_t)(ct & 0xffffu), tb = (int32_t)(ct >> 16);
        int32_t tl = (g_top * gl + 16384) >> 15;
        int32_t tr = (g_top * gr + 16384) >> 15;
        g[8]  = (tl * tf + 16384) >> 16;
        g[9]  = (tr * tf + 16384) >> 16;
        g[10] = (tl * tb + 16384) >> 16;
        g[11] = (tr * tb + 16384) >> 16;
    }
    if (g_ear > 0) {
        int32_t wf = 0, ws = 0, wb = 0;
        uint32_t cy = cs_u15(y <= 16384 ? (y << 1) : ((y - 16384) << 1));
        int32_t c0 = (int32_t)(cy & 0xffffu), s0 = (int32_t)(cy >> 16);
        if (y <= 16384) { wf = c0; ws = s0; }
        else            { ws = c0; wb = s0; }
        if (wf > 0) {
            uint32_t ca = cs_u15(x <= 16384 ? (x << 1) : ((x - 16384) << 1));
            int32_t gf = (g_ear * wf + 16384) >> 15;
            int32_t c1 = (gf * (int32_t)(ca & 0xffffu) + 16384) >> 16;
            int32_t s1 = (gf * (int32_t)(ca >> 16) + 16384) >> 16;
            if (x <= 16384) { g[0] = c1; g[2] = s1; }
            else            { g[2] = c1; g[1] = s1; }
        }
        if (ws > 0) {
            int32_t gs = (g_ear * ws + 16384) >> 15;
            g[6] = (gs * gl + 16384) >> 16;
            g[7] = (gs * gr + 16384) >> 16;
        }
        if (wb > 0) {
            int32_t gb = (g_ear * wb + 16384) >> 15;
            g[4] = (gb * gl + 16384) >> 16;
            g[5] = (gb * gr + 16384) >> 16;
        }
    }
}

static int32_t q15_scale(int32_t v, int32_t denom)
{
    return (v * 32768) / denom;
}

static uint32_t read_sp5(struct br *b)
{
    return ((uint32_t)br_read(b, 5) * 16384u + 15u) / 31u;
}

static void pan_obj_q14(int32_t x, int32_t y, int32_t z, int elev_en,
                        int sm, const int32_t sp[3], int32_t out[12])
{
    if (!sm || !(sp[0] | sp[1] | sp[2])) {
        pan_point_q14(x, y, z, elev_en, out);
        return;
    }
    static const int8_t off[7][3] = {
        {0,0,0}, {-1,0,0}, {1,0,0}, {0,-1,0}, {0,1,0}, {0,0,-1}, {0,0,1}
    };
    int ns = (elev_en && sp[2] > 0) ? 7 : 5;
    uint32_t pow_q28[12];
    memset(pow_q28, 0, sizeof(pow_q28));
    int32_t gp[12];
    for (int i = 0; i < ns; i++) {
        pan_point_q14(x + off[i][0] * sp[0], y + off[i][1] * sp[1],
                      z + off[i][2] * sp[2], elev_en, gp);
        for (int k = 0; k < 12; k++)
            pow_q28[k] += (uint32_t)(gp[k] * gp[k]);
    }
    for (int k = 0; k < 12; k++)
        out[k] = (int32_t)isqrt32(pow_q28[k] / (uint32_t)ns);
}

/* bed_id 编码：0..11 直接对单一 7.1.4 声道；12=Ltm, 13=Rtm, 14=Lw, 15=Rw (-3dB 分束)；高 4 位=15 无副声道 */
static void push_bed(int8_t *beds, uint32_t *nb, uint8_t v)
{
    if (*nb < MAX_OBJ) beds[(*nb)++] = (int8_t)(v & 15u);
    if ((v >> 4) != 15u && *nb < MAX_OBJ) beds[(*nb)++] = (int8_t)(v >> 4);
}

static void apply_bed_gain(int32_t bed_id, int32_t glin_q12, int32_t out[12])
{
    static const uint8_t bs[4][2] = {{8, 10}, {9, 11}, {0, 6}, {1, 7}};
    int32_t g14 = glin_q12 << 2;
    if (bed_id < 12) {
        out[bed_id] += g14;
    } else {
        int32_t g3 = (g14 * 11585 + 8192) >> 14;
        out[bs[bed_id - 12][0]] += g3;
        out[bs[bed_id - 12][1]] += g3;
    }
}

static uint32_t read_gain_q12(struct br *b)
{
    uint32_t gf = br_read(b, 2);
    if (gf < 2) return gf ? 0 : 4096;
    uint32_t code = br_read(b, 6);
    return code < 63 ? gain_q12[code] : 0;
}

/* 解析一帧 OAMD，填充 ctx->cur_g，返回 1 成功 / 0 失败（外层退回直通） */
static int parse_oamd_frame(struct render_ctx *ctx, const uint8_t *buf, uint32_t len,
                            uint32_t ns, uint32_t *ramp_out, int *mode_changed)
{
    if (!buf || len < 4)
        return 0;
    uint32_t npay = (uint32_t)buf[0] + 1u;
    uint32_t pay_off = 1u + npay * 3u;
    if (pay_off > len)
        return 0;
    uint32_t plen = ((uint32_t)buf[2] << 8) | buf[3];
    if (!plen || pay_off + plen > len)
        return 0;
    const uint8_t *pay = buf + pay_off;

    struct br b = { pay, 0, plen * 8u };
    (void)br_read(&b, 2); /* version */
    uint32_t oc = br_cnt(&b) + 1u;
    if (oc > MAX_OBJ)
        oc = MAX_OBJ;

    int8_t beds[MAX_OBJ];
    memset(beds, -1, sizeof(beds));
    uint32_t nb = 0;

    if (br_read(&b, 1)) {
        if (br_read(&b, 1))
            push_bed(beds, &nb, 0xf3);
    } else {
        uint32_t flg = br_read(&b, 4);
        if (flg & 2u)
            return 0;
        if (flg & 1u) {
            (void)br_read(&b, 1); /* b_bed_chan_dist */
            uint32_t ninst = br_read(&b, 1) ? (br_read(&b, 3) + 2u) : 1u;
            for (uint32_t k = 0; k < ninst; k++) {
                if (br_read(&b, 1)) {
                    push_bed(beds, &nb, 0xf3);
                } else {
                    if (!br_read(&b, 1))
                        return 0;
                    uint32_t m10 = br_read(&b, 10);
                    /* 低 4 位=主声道, 高 4 位=副声道 (15 表示无副声道) */
                    static const uint8_t bmap[10] = {
                        0x10, 0xf2, 0xf3, 0x76, 0x54, 0x98, 0xdc, 0xba, 0xfe, 0xf3
                    };
                    for (int bit = 0; bit < 10; bit++)
                        if ((m10 >> bit) & 1u)
                            push_bed(beds, &nb, bmap[bit]);
                }
            }
        }
        if (flg & 4u)
            (void)br_cnt(&b);
    }

    int chg = !ctx->has_prev || ctx->prev_oc != oc;
    for (uint32_t i = 0; i < oc && !chg; i++)
        if (ctx->prev_bed[i] != beds[i]) chg = 1;
    *mode_changed = chg;
    ctx->prev_oc = oc;
    memcpy(ctx->prev_bed, beds, MAX_OBJ);

    br_opt(&b, 1, 4);
    uint32_t ecnt = br_read(&b, 4);

    memset(ctx->cur_g, 0, sizeof(ctx->cur_g));
    uint32_t ramp = 0;
    int got_elem1 = 0;

    for (uint32_t ei = 0; ei < ecnt; ei++) {
        uint32_t eid = br_read(&b, 4);
        uint32_t esz = br_var(&b, 4) + 1u;
        uint32_t elem_end = b.pos + esz * 8u;
        if (elem_end > b.end)
            break;
        (void)br_read(&b, 1); /* b_discard */
        if (eid == 1 && !got_elem1) {
            got_elem1 = 1;
            uint32_t so = br_read(&b, 2);
            if (so) (void)br_read(&b, so == 1 ? 2 : 5);
            uint32_t nblk = br_read(&b, 3) + 1u;
            if (nblk != 1)
                return 0;
            (void)br_read(&b, 6);
            uint32_t rc = br_read(&b, 2);
            if (rc == 3) ramp = br_read(&b, 1) ? ramp_ext[br_read(&b, 4)] : br_read(&b, 11);
            else if (rc) ramp = (rc << 10) - 512u;
            br_opt(&b, 0, 5);

            for (uint32_t oi = 0; oi < oc; oi++) {
                if (br_read(&b, 1)) {
                    (void)br_read(&b, 1);
                    continue;
                }
                uint32_t glin_q12 = read_gain_q12(&b);
                br_opt(&b, 0, 5);
                if (beds[oi] >= 0) {
                    apply_bed_gain(beds[oi], (int32_t)glin_q12, ctx->cur_g[oi]);
                } else {
                    int32_t xr = (int32_t)br_read(&b, 6);
                    int32_t yr = (int32_t)br_read(&b, 6);
                    int zpos = (int)br_read(&b, 1);
                    int32_t zmag = (int32_t)br_read(&b, 4);
                    int32_t zr = zpos ? zmag : -zmag;
                    br_opt(&b, 1, 4);
                    (void)br_read(&b, 3);
                    int elev_en = (int)br_read(&b, 1);
                    int sm = (int)br_read(&b, 2);
                    int32_t sp[3] = {0, 0, 0};
                    if (sm == 1 || sm == 2) {
                        for (int k = 0; k < 3; k++)
                            sp[k] = (sm == 1 && k) ? sp[0] : (int32_t)read_sp5(&b);
                    }
                    br_opt(&b, 1, 5);
                    (void)br_read(&b, 1);
                    if (glin_q12) {
                        int32_t p14[12];
                        pan_obj_q14(q15_scale(xr, 62), q15_scale(yr, 62),
                                    q15_scale(zr, 15), elev_en, sm, sp, p14);
                        for (int k = 0; k < 12; k++)
                            ctx->cur_g[oi][k] = (int32_t)(((int64_t)p14[k] * glin_q12 + 2048) >> 12);
                    }
                }
                (void)br_read(&b, 1); /* _b_end */
            }
        }
        b.pos = elem_end;
    }

    if (ramp > ns) ramp = ns;
    *ramp_out = ramp;
    return got_elem1;
}

/* 这一帧所有对象都只落在前左右（如 IMS：核心给的 OAMD 只有 L/R 两个床声道） */
static int only_front_lr(const struct render_ctx *ctx)
{
    for (int o = 0; o < MAX_OBJ; o++)
        for (int k = 2; k < MAX_SPK; k++)
            if (ctx->cur_g[o][k])
                return 0;
    return 1;
}

static __attribute__((noinline)) int16_t soft_limit(int32_t v)
{
    const int32_t T = 29491;
    const int32_t K = 3276;
    int32_t av = v < 0 ? -v : v;
    if (av > T) {
        int32_t d = av - T;
        av = T + (int32_t)(((int64_t)K * d) / (d + K));
        v = v < 0 ? -av : av;
    }
    return (int16_t)v;
}

/*
 * 48 kHz 双级 Q28 Biquad 系数表：[档位 0..2][级 0..1][b0, b1, b2, -a1, -a2]
 *   对齐用户杜比「动态」场景 EQ（47-234Hz 高、469-656Hz 干净凹谷去闷、2.5-6kHz 清晰响亮）+ Atmos -18 LUFS 响度补偿：
 *   档位 1（清澈均衡）：  +6.0 dB 增益 + 165Hz +2.5dB Low-Shelf + 560Hz -2.5dB (Q=0.8)
 *   档位 2（对齐动态EQ）：+7.5 dB 增益 + 175Hz +2.0dB Low-Shelf + 560Hz -3.0dB (Q=0.75)
 *   档位 3（高响厚实）：  +9.0 dB 增益 + 180Hz +2.5dB Low-Shelf + 550Hz -3.5dB (Q=0.75)
 */
static const int32_t tune_bq[3][2][5] = {
    {
        { 536914812, -1054179066, 517548256, 528358889, -260030172 },
        { 265064826,  -508547880, 244852449, 508547880, -241481818 }
    },
    {
        { 637847549, -1252010166, 614531283, 527984297, -259672331 },
        { 264135618,  -506062731, 243289816, 506062731, -238989977 }
    },
    {
        { 758521736, -1487648746, 729603993, 527858858, -259550313 },
        { 263502508,  -505809833, 243621033, 505809833, -238688085 }
    }
};

static void apply_tune(struct render_ctx *ctx, uint32_t ns)
{
    if (!ctx->tune_cnt--) {
        uint32_t m = read_tune();
        if (m != ctx->tune_mode) {
            ctx->tune_mode = m;
            memset(ctx->eq_z, 0, sizeof(ctx->eq_z));
            log_print(4, TAG, "AC4 tune: %u", m);
        }
        ctx->tune_cnt = SETTLE - 1;
    }
    uint32_t mode = ctx->tune_mode;
    if (!mode)
        return;

    const int32_t *bq0 = tune_bq[mode - 1][0];
    int16_t *row = ctx->out_pcm;
    for (uint32_t s = 0; s < ns; s++, row += MAX_SPK) {
        int64_t *z = ctx->eq_z[0][0];
        for (int k = 0; k < 2; k++) {
            int64_t x = (int64_t)row[k] << 12;
            const int32_t *c = bq0;
            for (int st = 0; st < 2; st++, z += 2, c += 5) {
                int64_t y = (c[0] * x + z[0]) >> 28;
                z[0] = c[1] * x + c[3] * y + z[1];
                z[1] = c[2] * x + c[4] * y;
                x = y;
            }
            row[k] = soft_limit((int32_t)((x + 2048) >> 12));
        }
    }
}

static void render_714_frame(struct render_ctx *ctx, uint32_t ns,
                             const uint8_t *oamd, uint32_t oamd_sz)
{
    uint32_t ramp = 0;
    int mode_changed = 0;
    int ok = parse_oamd_frame(ctx, oamd, oamd_sz, ns, &ramp, &mode_changed);
    /* 第一帧就定这首按几个声道交出去：播放器（如 QQ音乐）只按第一帧建音轨，中途改声道会炸音 */
    if (!ctx->out_ch) {
        /* 没有对象（如 IMS）默认只交前左右 2 声道；AC4_IMS=1 时仍交 12 声道，L/R 放在前左右给空间音频渲染（同 1.3.0） */
        int obj = ok && !only_front_lr(ctx);
        ctx->has_obj = (uint32_t)obj;
        ctx->out_ch = obj || ims_spatial() ? 12 : 2;
        /* 后台小程序读这一行给通知标 AC4 IMS：看 objects，不看声道数 */
        log_print(4, TAG, "AC4 first frame: %u ch, objects %d", ctx->out_ch, obj);
    }
    if (!ok) {
        /* 非对象或无 OAMD 流（如双声道 AC4）：前 2 路直通，其余置零 */
        ctx->has_prev = 0;
        memset(ctx->out_pcm, 0, ns * MAX_SPK * 2u);
        const int16_t *in = ctx->obj_pcm;
        int16_t *out = ctx->out_pcm;
        for (uint32_t s = 0; s < ns; s++, in += MAX_OBJ, out += MAX_SPK) {
            out[0] = in[0];
            out[1] = in[1];
        }
    } else {
        if (!ctx->has_prev || mode_changed) {
            memcpy(ctx->prev_g, ctx->cur_g, sizeof(ctx->prev_g));
            ctx->has_prev = 1;
            ramp = 0;
        }

        int npairs = 0;
        int32_t iramp = (int32_t)ramp;
        for (int o = 0; o < MAX_OBJ; o++) {
            for (int k = 0; k < MAX_SPK; k++) {
                int32_t g0 = ctx->prev_g[o][k];
                int32_t g1 = ctx->cur_g[o][k];
                if (!(g0 | g1))
                    continue;
                struct active_pair *p = &ctx->pairs[npairs++];
                p->obj = (uint8_t)o;
                p->spk = (uint8_t)k;
                p->g1 = g1;
                p->g_q20 = g0 << 6;
                p->step_q20 = (iramp > 0 && g1 != g0) ? (((g1 - g0) << 6) / iramp) : 0;
            }
        }

        const int16_t *in = ctx->obj_pcm;
        int16_t *out = ctx->out_pcm;
        for (uint32_t s = 0; s < ns; s++, in += MAX_OBJ, out += MAX_SPK) {
            int64_t acc[12];
            memset(acc, 0, sizeof(acc));
            int ramping = (int32_t)s < iramp;
            for (int i = 0; i < npairs; i++) {
                struct active_pair *p = &ctx->pairs[i];
                int32_t g;
                if (ramping) {
                    p->g_q20 += p->step_q20;
                    g = p->g_q20 >> 6;
                } else {
                    g = p->g1;
                }
                acc[p->spk] += (int64_t)in[p->obj] * g;
            }
            for (int k = 0; k < 12; k++)
                out[k] = soft_limit((int32_t)((acc[k] + 8192) >> 14));
        }

        memcpy(ctx->prev_g, ctx->cur_g, sizeof(ctx->prev_g));
    }
    if (!ctx->has_obj)
        apply_tune(ctx, ns);
}

LOCAL int32_t dec_body(void *h, void *dyn, void *io_buf, uint32_t *ns_out, char *wrap)
{
    if (!wrap || *(int32_t *)(wrap + BASE_CH) != 12)
        return orig_decode(h, dyn, io_buf, ns_out);
    struct render_ctx *ctx = get_ctx(wrap);
    if (!ctx)
        return orig_decode(h, dyn, io_buf, ns_out);

    if (!ctx->obj_ptrs[0]) {
        for (int i = 0; i < MAX_OBJ; i++)
            ctx->obj_ptrs[i] = ctx->obj_pcm + i;
    }

    struct dlb_buf db = { MAX_OBJ, 0, MAX_OBJ, 4, 0, ctx->obj_ptrs };
    int32_t r = orig_decode(h, dyn, &db, ns_out);
    if (r)
        return r;

    uint32_t ns = *ns_out;
    if (ns > MAX_SAMP)
        ns = MAX_SAMP;

    struct oamd_desc od = { ctx->oamd_buf, 0 };
    orig_get_oamd(h, &od);
    render_714_frame(ctx, ns, ctx->oamd_buf, od.size <= OAMD_CAP ? (uint32_t)od.size : OAMD_CAP);
    return 0;
}

LOCAL int32_t out_body(char *client, char *exec, int16_t *out_pcm, char *ext)
{
    if (!exec || *(int32_t *)(exec + 0x90) != 12)
        return orig_processac4output(client, exec, out_pcm);

    char *wrap = *(char **)(exec + EXEC_WRAP);
    struct render_ctx *ctx = wrap ? get_ctx(wrap) : 0;
    /* 这首没有对象：只交前左右两路，并告诉 C2 这帧是 2 声道（ext 认不出就照旧 12） */
    int oc = 12;
    if (ctx && ctx->out_ch == 2 && !bad_ptr(ext)) {
        oc = 2;
        *(int32_t *)(ext + EXT_OUT_CH) = 2;
    }
    *(int32_t *)(exec + 0) = oc;
    int32_t ns = *(int32_t *)(exec + 0x94);
    if (ns <= 0 || !out_pcm)
        return 0;
    if (ns > MAX_SAMP)
        ns = MAX_SAMP;
    size_t fb = (size_t)oc * 2;
    int32_t skip = *(int32_t *)(client + CL_SKIP);
    int32_t fade = *(int32_t *)(client + CL_FADE);
    if (!ctx || skip >= ns) {
        memset(out_pcm, 0, (size_t)ns * fb);
        if (ctx) *(int32_t *)(client + CL_SKIP) = skip - ns;
        return 0;
    }

    if (oc == 12) {
        memcpy(out_pcm, ctx->out_pcm, (size_t)ns * 24);
    } else {
        int16_t *d = out_pcm;
        const int16_t *p = ctx->out_pcm;
        int32_t s = ns;
        do {
            d[0] = p[0];
            d[1] = p[1];
            d += 2;
            p += MAX_SPK;
        } while (--s);
    }
    if (fade > 0) {
        if (skip > 0)
            memset(out_pcm, 0, (size_t)skip * fb);
        int32_t rem = ns - skip;
        int32_t flen = rem < 256 ? rem : 256;
        int16_t *row = out_pcm + skip * oc;
        for (int32_t i = 0; i < flen; i++, row += oc) {
            for (int c = 0; c < oc; c++)
                row[c] = (int16_t)(((int32_t)row[c] * i) / flen);
        }
        *(int32_t *)(client + CL_SKIP) = 0;
        *(int32_t *)(client + CL_FADE) = 0;
    }
    return 0;
}

#ifdef __aarch64__
__attribute__((naked, section(".text.entry"))) void hook_entry(void)
{
    __asm__("b stub_qm\n\t"          /* +0  ac4dec_wrapper_query_memory */
            "b stub_op\n\t"          /* +4  ac4dec_wrapper_open */
            "b stub_ep\n\t"          /* +8  ac4dec_wrapper_decode 输出配置 */
            "b ac4_out_channels\n\t" /* +12 Ac4DynamicConfig 虚表 0x78 */
            "b stub_pc\n\t"          /* +16 C2SoftAc4Dec::process 每帧检查 */
            "b stub_dec\n\t"         /* +20 ac4dec_wrapper_decode 调核心解码 */
            "b stub_out\n\t"         /* +24 Ac4DecClient::ac4dec_process 调 processac4output */
            "b stub_chrange");       /* +28 C2SoftAc4Dec::IntfImpl raw.channel-count 范围 */
}

__attribute__((naked)) void stub_qm(void)
{
    __asm__("ldr x2, [sp, #0x60]\n\tmov x3, #0\n\tmov w4, #1\n\tb qm_common");
}

__attribute__((naked)) void stub_op(void)
{
    __asm__("ldr x2, [sp, #0x70]\n\tmov x3, x21\n\tmov w4, #0\n\tb qm_common");
}

__attribute__((naked)) void stub_pc(void)
{
    __asm__("stp x29, x30, [sp, #-32]!\n\t"
            "mov x29, sp\n\t"
            "str x0, [sp, #16]\n\t"
            "blr x8\n\t"
            "ldr x0, [sp, #16]\n\t"
            "bl pc_body\n\t"
            "ldp x29, x30, [sp], #32\n\t"
            "ret");
}

__attribute__((naked)) void stub_ep(void)
{
    __asm__("ldr w3, [x9, x8, lsl #2]\n\t"
            "ldr w9, [x20, #0x110]\n\t"
            "cmp w9, #2\n\t"
            "b.le 1f\n\t"
            "stp x1, x30, [sp, #-16]!\n\t"
            "mov w0, w9\n\t"
            "bl ep_body\n\t"
            "mov w3, w0\n\t"
            "ldp x1, x30, [sp], #16\n"
            "1:\n\t"
            "ret");
}

__attribute__((naked)) void stub_dec(void)
{
    __asm__("mov x4, x20\n\tb dec_body");
}

__attribute__((naked)) void stub_out(void)
{
    __asm__("mov x3, x19\n\tb out_body");   /* ac4dec_process 把 ext 放在 x19 */
}

__attribute__((naked)) void stub_chrange(void)
{
    __asm__("mov w9, #1\n\t"
            "mov w10, #12\n\t"
            "stp w9, w10, [x29, #-0x70]\n\t"
            "stp w9, w9, [x29, #-0x68]\n\t"
            "ret");
}
#endif
