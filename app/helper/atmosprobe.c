// 游戏杜比全景声自检用：按三角洲行动杜比插件（libDolbyAtmosRenderer.so）的做法，
// 用 OpenSL ES 建一个 8 声道、48 kHz、float、5.1.2（0xC003F）的播放器，放几秒静音。
// 建得出来，游戏就会开全景声；放的过程中系统会走一遍完整的游戏杜比链路（日志由 atmoscheck.sh 看）。
// 只放静音，不抢音频焦点。
// 用法：atmosprobe [秒数，默认 3]
// 输出一行：create=<结果> realize=<结果> buffers=<放完的缓冲数>（每个 10 ms，实时应为每秒约 100 个）
// OpenSL ES 在 NDK 里标了“已弃用”，但游戏用的就是它，必须照用
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define FRAMES 480   // 10 ms
#define CH 8

static float buf[FRAMES * CH];   // 全是 0
static volatile int done;

static void cb(SLAndroidSimpleBufferQueueItf q, void *ctx)
{
    (void)ctx;
    done++;
    (*q)->Enqueue(q, buf, sizeof buf);
}

int main(int argc, char **argv)
{
    int sec = argc > 1 ? atoi(argv[1]) : 3;
    if (sec < 1 || sec > 30) sec = 3;
    SLObjectItf e = NULL, mix = NULL, p = NULL;
    SLEngineItf eng;
    if (slCreateEngine(&e, 0, NULL, 0, NULL, NULL) != SL_RESULT_SUCCESS ||
        (*e)->Realize(e, SL_BOOLEAN_FALSE) != SL_RESULT_SUCCESS ||
        (*e)->GetInterface(e, SL_IID_ENGINE, &eng) != SL_RESULT_SUCCESS ||
        (*eng)->CreateOutputMix(eng, &mix, 0, NULL, NULL) != SL_RESULT_SUCCESS ||
        (*mix)->Realize(mix, SL_BOOLEAN_FALSE) != SL_RESULT_SUCCESS) {
        puts("engine=fail");
        return 2;
    }
    SLDataLocator_AndroidSimpleBufferQueue loc = {SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE, 2};
    SLAndroidDataFormat_PCM_EX fmt = {SL_ANDROID_DATAFORMAT_PCM_EX, CH, SL_SAMPLINGRATE_48, 32, 32, 0xC003F,
                                      SL_BYTEORDER_LITTLEENDIAN, SL_ANDROID_PCM_REPRESENTATION_FLOAT};
    SLDataSource src = {&loc, &fmt};
    SLDataLocator_OutputMix lm = {SL_DATALOCATOR_OUTPUTMIX, mix};
    SLDataSink sink = {&lm, NULL};
    SLInterfaceID ids[2] = {SL_IID_PLAY, SL_IID_ANDROIDSIMPLEBUFFERQUEUE};
    SLboolean req[2] = {SL_BOOLEAN_TRUE, SL_BOOLEAN_TRUE};
    SLresult cr = (*eng)->CreateAudioPlayer(eng, &p, &src, &sink, 2, ids, req);
    SLresult rr = SL_RESULT_UNKNOWN_ERROR;
    if (cr == SL_RESULT_SUCCESS) {
        rr = (*p)->Realize(p, SL_BOOLEAN_FALSE);
        if (rr == SL_RESULT_SUCCESS) {
            SLPlayItf pl;
            SLAndroidSimpleBufferQueueItf q;
            if ((*p)->GetInterface(p, SL_IID_PLAY, &pl) == SL_RESULT_SUCCESS &&
                (*p)->GetInterface(p, SL_IID_ANDROIDSIMPLEBUFFERQUEUE, &q) == SL_RESULT_SUCCESS &&
                (*q)->RegisterCallback(q, cb, NULL) == SL_RESULT_SUCCESS) {
                (*q)->Enqueue(q, buf, sizeof buf);
                (*q)->Enqueue(q, buf, sizeof buf);
                (*pl)->SetPlayState(pl, SL_PLAYSTATE_PLAYING);
                sleep((unsigned)sec);
                (*pl)->SetPlayState(pl, SL_PLAYSTATE_STOPPED);
            }
        }
        (*p)->Destroy(p);
    }
    printf("create=%u realize=%u buffers=%d seconds=%d\n", (unsigned)cr, (unsigned)rr, done, sec);
    (*mix)->Destroy(mix);
    (*e)->Destroy(e);
    return cr == SL_RESULT_SUCCESS && rr == SL_RESULT_SUCCESS ? 0 : 1;
}
