// 照搬三角洲 libDolbyAtmosRenderer.so @0xadc8 的探测：OpenSL ES 建 8 声道 48k float 5.1.2 播放器。
// 编译：$NDK/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android29-clang -O2 -o slprobe slprobe.c -lOpenSLES
// 用法：adb push slprobe /data/local/tmp/ && adb shell /data/local/tmp/slprobe [播放秒数]
#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <unistd.h>

static float buf[2][480 * 8];
static int nbuf;
static int tone_ch = -1;   // 在这个声道放提示音（每 0.5 秒响 0.12 秒、880 Hz）；-1 放静音
static long frame_no;
static void fill(SLAndroidSimpleBufferQueueItf q, int i) {
    for (int f = 0; f < 480; f++, frame_no++) {
        long t = frame_no % 24000;
        float v = (tone_ch >= 0 && t < 5760) ? 0.3f * sinf(2 * 3.14159265f * 880.0f * frame_no / 48000.0f) : 0.0f;
        for (int c = 0; c < 8; c++) buf[i][f * 8 + c] = (c == tone_ch) ? v : 0.0f;
    }
    (*q)->Enqueue(q, buf[i], sizeof buf[i]);
}
static void cb(SLAndroidSimpleBufferQueueItf q, void *ctx) { fill(q, nbuf++ & 1); }

static int probe(SLEngineItf eng, SLObjectItf mix, SLuint32 ch, SLuint32 mask, int play_sec) {
    SLDataLocator_AndroidSimpleBufferQueue loc = {SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE, 2};
    SLAndroidDataFormat_PCM_EX fmt = {SL_ANDROID_DATAFORMAT_PCM_EX, ch, SL_SAMPLINGRATE_48, 32, 32, mask,
                                      SL_BYTEORDER_LITTLEENDIAN, SL_ANDROID_PCM_REPRESENTATION_FLOAT};
    SLDataSource src = {&loc, &fmt};
    SLDataLocator_OutputMix lm = {SL_DATALOCATOR_OUTPUTMIX, mix};
    SLDataSink sink = {&lm, NULL};
    SLInterfaceID ids[3] = {SL_IID_PLAY, SL_IID_ANDROIDSIMPLEBUFFERQUEUE, SL_IID_ANDROIDCONFIGURATION};
    SLboolean req[3] = {SL_BOOLEAN_TRUE, SL_BOOLEAN_TRUE, SL_BOOLEAN_FALSE};
    SLObjectItf p = NULL;
    SLresult r = (*eng)->CreateAudioPlayer(eng, &p, &src, &sink, 2, ids, req);
    printf("ch=%u mask=0x%x CreateAudioPlayer=%u", ch, mask, r);
    if (r == SL_RESULT_SUCCESS) {
        r = (*p)->Realize(p, SL_BOOLEAN_FALSE);
        printf(" Realize=%u", r);
        if (r == SL_RESULT_SUCCESS && play_sec) {
            SLPlayItf pl; SLAndroidSimpleBufferQueueItf q;
            (*p)->GetInterface(p, SL_IID_PLAY, &pl);
            (*p)->GetInterface(p, SL_IID_ANDROIDSIMPLEBUFFERQUEUE, &q);
            (*q)->RegisterCallback(q, cb, NULL);
            tone_ch = tone_ch < (int)ch ? tone_ch : -1;
            fill(q, 0); fill(q, 1);
            (*pl)->SetPlayState(pl, SL_PLAYSTATE_PLAYING);
            sleep(play_sec);
            printf(" played_buffers=%d", nbuf);
        }
        (*p)->Destroy(p);
    }
    printf("\n");
    return r;
}

int main(int argc, char **argv) {
    int play = argc > 1 ? atoi(argv[1]) : 0;
    if (argc > 2) tone_ch = atoi(argv[2]);   // 5.1.2 声道顺序：0 左前 1 右前 2 正中 3 低音 4 左后 5 右后 6 左上 7 右上
    if (argc > 3) { // 只放 5.1.2 这一条
        SLObjectItf e, mix; SLEngineItf eng;
        slCreateEngine(&e, 0, NULL, 0, NULL, NULL); (*e)->Realize(e, SL_BOOLEAN_FALSE);
        (*e)->GetInterface(e, SL_IID_ENGINE, &eng); (*eng)->CreateOutputMix(eng, &mix, 0, NULL, NULL);
        (*mix)->Realize(mix, SL_BOOLEAN_FALSE);
        return probe(eng, mix, 8, 0xC003F, play) != 0;
    }
    SLObjectItf e, mix; SLEngineItf eng;
    if (slCreateEngine(&e, 0, NULL, 0, NULL, NULL)) { puts("slCreateEngine failed"); return 1; }
    (*e)->Realize(e, SL_BOOLEAN_FALSE);
    (*e)->GetInterface(e, SL_IID_ENGINE, &eng);
    (*eng)->CreateOutputMix(eng, &mix, 0, NULL, NULL);
    (*mix)->Realize(mix, SL_BOOLEAN_FALSE);
    probe(eng, mix, 2, 0x3, 0);
    probe(eng, mix, 6, 0x3f, 0);
    probe(eng, mix, 8, 0x63f, 0);
    int r = probe(eng, mix, 8, 0xC003F, play);   // 游戏用的就是这一条
    printf(r == 0 ? "=> 游戏会判定: Device can support 5.1.2 Atmos Game\n" : "=> 游戏会判定: Device does not support Atmos Game\n");
    return 0;
}
