/*
 * 给游戏杜比（GameDAP）用的 AIDL 外壳（libswgdpaidl.so，由 libswdapaidl.so 改来）加 8 进 2 出：
 * 原外壳只会“进几个声道就出几个声道”，游戏的 5.1.2 进来要出双声道，三处改动：
 *
 * 1. applyConfig 给杜比库配置时，输出声道照输出的布局填（原来照抄输入），
 *    输入声道也直接用 AIDL 给的布局（位定义和老接口一样），不再按声道数查表。
 * 2. process 按输入能读的量处理（原来取输入、输出两边的较小值，输出小 4 倍就只处理 1/4）。
 * 3. effectProcessImpl 一次读入 N 帧 × 输入声道，写出 N 帧 × 输出声道，分块经栈上缓冲转写。
 *
 * 只用相对寻址，链接到代码段末尾空白（地址见 hook_gdp.ld）。
 */
#include <stddef.h>
#include <stdint.h>

#ifndef LOCAL
#define LOCAL __attribute__((visibility("hidden")))
#endif

struct abuf { size_t frames; float *raw; };
typedef int32_t (*process_fn)(void *h, struct abuf *in, struct abuf *out);

#define EFF_CTX     0x130   /* DolbyDapEffect -> DolbyDapContext* */
#define CTX_IN_FS   0x10    /* EffectContext::mInputFrameSize（字节） */
#define CTX_OUT_FS  0x18    /* EffectContext::mOutputFrameSize（字节） */
#define CTX_HANDLE  0x1e0   /* 老接口的 effect_handle_t */
#define CTX_IN_CH   0x1e8   /* applyConfig 记下的输入声道数 */

#define CHUNK 256           /* 每块帧数；栈上缓冲 CHUNK × 8 声道 */

struct st { uint64_t a, b; };   /* IEffect::Status：a = status | consumed<<32，b = produced */

static struct st ret(int32_t consumed, int32_t produced)
{
    struct st r = { (uint64_t)(uint32_t)consumed << 32, (uint32_t)produced };
    return r;
}

struct st hook_epi(char *self, float *in, float *out, int32_t samples)
{
    char *ctx = *(char **)(self + EFF_CTX);
    if (!ctx) goto passthru;
    void ***h = *(void ****)(ctx + CTX_HANDLE);
    if (!h || !**h) goto passthru;
    int32_t ich = *(int32_t *)(ctx + CTX_IN_CH);
    if (ich <= 0) goto passthru;
    int32_t och = (int32_t)(*(uint64_t *)(ctx + CTX_OUT_FS) / sizeof(float));
    int32_t ifs = (int32_t)(*(uint64_t *)(ctx + CTX_IN_FS) / sizeof(float));
    process_fn proc = (process_fn)**h;
    int32_t frames = samples / ich;

    if (och <= 0 || och > 8 || ifs != ich || och == ich) {   /* 原来的做法 */
        struct abuf ib = { (size_t)frames, in }, ob = { (size_t)frames, out };
        if (proc(h, &ib, &ob) != 0 && in != out)
            for (int32_t i = 0; i < samples; i++) out[i] = in[i];
        return ret(samples, samples);
    }

    float tmp[CHUNK * 8];
    for (int32_t done = 0; done < frames; ) {
        int32_t n = frames - done < CHUNK ? frames - done : CHUNK;
        struct abuf ib = { (size_t)n, in + (size_t)done * ich }, ob = { (size_t)n, tmp };
        int32_t r = proc(h, &ib, &ob);
        float *dst = out + (size_t)done * och;        /* 只会写到已读过的输入上 */
        for (int32_t i = 0; i < n * och; i++) dst[i] = r == 0 ? tmp[i] : 0.0f;
        done += n;
    }
    return ret(frames * ich, frames * och);

passthru:
    if (in != out)
        for (int32_t i = 0; i < samples; i++) out[i] = in[i];
    return ret(samples, samples);
}

/*
 * applyConfig 里 0x196fc（mov w9,#4）换成 bl 这里。x1 = Parameter::Common，
 * sp 是 applyConfig 的栈：老接口配置在 sp+0x10，输入声道 sp+0x24，输出声道 sp+0x5c。
 * AudioChannelLayout：值在 +0xc/+0xa4，种类在 +0x10/+0xa8，3 = layoutMask。
 */
__asm__(
    ".section .text.hook_cfg,\"ax\"\n"
    ".globl hook_cfg\n"
    ".hidden hook_cfg\n"
    "hook_cfg:\n"
    "  ldr w10, [x1, #0x10]\n"
    "  cmp w10, #3\n"
    "  b.ne 1f\n"
    "  ldr w11, [x1, #0xc]\n"
    "  str w11, [sp, #0x24]\n"
    "1:\n"
    "  mov w11, #3\n"                 /* 输出不是 layoutMask 就按双声道 */
    "  ldr w10, [x1, #0xa8]\n"
    "  cmp w10, #3\n"
    "  b.ne 2f\n"
    "  ldr w11, [x1, #0xa4]\n"
    "2:\n"
    "  str w11, [sp, #0x5c]\n"
    "  mov w9, #4\n"
    "  ret\n"
    /*
     * process 里 0x2d8d4（lsr x8,x0,#2，输出能写的样本数）换成 bl 这里：
     * 换算成同样帧数的输入样本数 = 输出样本 × 输入帧大小 / 输出帧大小。x19 = EffectImpl。
     */
    ".section .text.hook_clamp,\"ax\"\n"
    ".globl hook_clamp\n"
    ".hidden hook_clamp\n"
    "hook_clamp:\n"
    "  lsr x8, x0, #2\n"
    "  ldr x9, [x19, #0x118]\n"
    "  cbz x9, 3f\n"
    "  ldp x10, x11, [x9, #0x10]\n"   /* 输入帧大小、输出帧大小 */
    "  cbz x11, 3f\n"
    "  mul x8, x8, x10\n"
    "  udiv x8, x8, x11\n"
    "3:\n"
    "  ret\n"
);
