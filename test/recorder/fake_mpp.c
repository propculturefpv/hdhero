// Stands in for the goggles' closed media libraries, so that the recorder can
// run on emulated ARM. Every call is logged with its arguments, and the
// pictures, sound and clock are always the same, so two runs can be compared.
//
// Settings: FAKE_FRAMES and FAKE_SOUNDS, how much to deliver and then go
// quiet; FAKE_SIZE, bytes in a picture. /tmp/card holds "mounted total free".
#define _GNU_SOURCE
#include "wrapper.h"
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/statfs.h>
#include <time.h>
#include <unistd.h>

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

static void say(const char *format, ...) {
    char line[4096];
    va_list args;
    va_start(args, format);
    int n = vsnprintf(line, sizeof line, format, args);
    va_end(args);
    pthread_mutex_lock(&lock);
    FILE *f = fopen("/tmp/calls.log", "a");
    fwrite(line, 1, n, f);
    fclose(f);
    pthread_mutex_unlock(&lock);
}

// Every 32-bit word that is not zero, with its place.
static const char *words(const void *data, size_t size, char *out) {
    const unsigned *word = data;
    char *at = out;
    *at = 0;
    for (size_t i = 0; i < size / 4; i++)
        if (word[i]) at += sprintf(at, " %zu:%u", i, word[i]);
    return out;
}

static int setting(const char *name, int otherwise) {
    const char *text = getenv(name);
    return text ? atoi(text) : otherwise;
}

time_t time(time_t *out) {
    if (out) *out = 1767323045;
    return 1767323045; // 2026-01-02 03:04:05
}

int statfs(const char *path, struct statfs *out) {
    int mounted = 1, total = 60000, free_mb = 50000;
    FILE *f = fopen("/tmp/card", "r");
    if (f) {
        fscanf(f, "%d %d %d", &mounted, &total, &free_mb);
        fclose(f);
    }
    memset(out, 0, sizeof *out);
    out->f_type = mounted ? 0x4d44 : 0x1021994;
    out->f_bsize = 1 << 15;
    out->f_blocks = (unsigned long long)total * 32;
    out->f_bfree = out->f_bavail = (unsigned long long)free_mb * 32;
    return 0;
}

// Calls that are only logged. The compiler compares them with the real headers.
#define SIMPLE(name)                    \
    int AW_MPI_##name(int a) {          \
        say(#name " %d\n", a);          \
        return 0;                       \
    }
#define SIMPLE2(name)                   \
    int AW_MPI_##name(int a, int b) {   \
        say(#name " %d %d\n", a, b);    \
        return 0;                       \
    }
#define WITH(name, type)                                             \
    int AW_MPI_##name(int a, type *p) {                        \
        char text[4096];                                             \
        say(#name " %d%s\n", a, words(p, sizeof *p, text));          \
        return 0;                                                    \
    }

// Tell the test, apart from the calls, that everything was delivered.
static void quiet(const char *what) {
    FILE *f = fopen("/tmp/quiet", "a");
    fprintf(f, "%s\n", what);
    fclose(f);
}

// -- system -------------------------------------------------------------------
int AW_MPI_SYS_SetConf(const MPP_SYS_CONF_S *c) {
    char text[4096];
    say("SYS_SetConf%s\n", words(c, sizeof *c, text));
    return 0;
}
int AW_MPI_SYS_Init(void) { say("SYS_Init\n"); return 0; }
int AW_MPI_SYS_Exit(void) { say("SYS_Exit\n"); return 0; }
int AW_MPI_SYS_Bind(MPP_CHN_S *a, MPP_CHN_S *b) {
    say("SYS_Bind %d,%d,%d -> %d,%d,%d\n", a->mModId, a->mDevId, a->mChnId, b->mModId, b->mDevId, b->mChnId);
    return 0;
}

// -- capture ------------------------------------------------------------------
static int port_open, inputs[32];
int AW_MPI_VI_CreateVipp(int port) {
    say("VI_CreateVipp %d%s\n", port, port_open ? " busy" : "");
    if (port_open) return ERR_VI_EXIST;
    port_open = 1;
    return 0;
}
int AW_MPI_VI_DestoryVipp(int port) { say("VI_DestoryVipp %d\n", port); port_open = 0; return 0; }
WITH(VI_SetVippAttr, VI_ATTR_S)
SIMPLE(VI_EnableVipp)
SIMPLE(VI_DisableVipp)
SIMPLE(ISP_Run)
SIMPLE(ISP_Stop)
int AW_MPI_VI_CreateVirChn(int port, int c, void *p) {
    if (inputs[c]) return ERR_VI_EXIST;
    inputs[c] = 1;
    say("VI_CreateVirChn %d %d %d\n", port, c, p != NULL);
    return 0;
}
int AW_MPI_VI_DestoryVirChn(int port, int c) { say("VI_DestoryVirChn %d %d\n", port, c); inputs[c] = 0; return 0; }
int AW_MPI_VI_SetVirChnAttr(int port, int c, void *p) {
    say("VI_SetVirChnAttr %d %d %d\n", port, c, p != NULL);
    return 0;
}
SIMPLE2(VI_EnableVirChn)
SIMPLE2(VI_DisableVirChn)

static unsigned char raw[1280 * 720 * 3 / 2];
int AW_MPI_VI_GetFrame(int port, int c, VIDEO_FRAME_INFO_S *frame, int wait) {
    say("VI_GetFrame %d %d %d\n", port, c, wait);
    memset(raw, 100, sizeof raw);
    memset(raw + 1280 * 480, 0, 1280 * 240); // The bottom third has no picture.
    memset(raw + 1280 * 720 + 1280 * 240, 0, 1280 * 120);
    memset(frame, 0, sizeof *frame);
    frame->mId = 42;
    frame->VFrame.mWidth = 1280;
    frame->VFrame.mHeight = 720;
    frame->VFrame.mPixelFormat = MM_PIXEL_FORMAT_YVU_SEMIPLANAR_420;
    // Not what the name says: libmpp_vi.so puts the bytes of each plane here.
    frame->VFrame.mStride[0] = 1280 * 720;
    frame->VFrame.mStride[1] = 1280 * 720 / 2;
    frame->VFrame.mpVirAddr[0] = raw;
    frame->VFrame.mpVirAddr[1] = raw + 1280 * 720;
    return 0;
}
int AW_MPI_VI_ReleaseFrame(int port, int c, VIDEO_FRAME_INFO_S *frame) {
    say("VI_ReleaseFrame %d %d %d\n", port, c, frame->mId);
    return 0;
}

// -- video encoder ------------------------------------------------------------
static struct {
    int used, type, frames, key, fps, quiet;
    MPPCallbackInfo callback;
    unsigned char *data;
} venc[16];
int AW_MPI_VENC_CreateChn(int c, const VENC_CHN_ATTR_S *a) {
    if (venc[c].used) return ERR_VENC_EXIST;
    char text[4096];
    say("VENC_CreateChn %d%s\n", c, words(a, sizeof *a, text));
    memset(&venc[c], 0, sizeof venc[c]);
    venc[c].used = 1;
    venc[c].fps = 60;
    venc[c].type = a->VeAttr.Type;
    venc[c].data = malloc(4 << 20);
    return 0;
}
int AW_MPI_VENC_DestroyChn(int c) { say("VENC_DestroyChn %d\n", c); venc[c].used = 0; free(venc[c].data); return 0; }
SIMPLE(VENC_ResetChn)
SIMPLE(VENC_StartRecvPic)
SIMPLE(VENC_StopRecvPic)
int AW_MPI_VENC_RegisterCallback(int c, MPPCallbackInfo *info) {
    say("VENC_RegisterCallback %d\n", c);
    venc[c].callback = *info;
    return 0;
}
int AW_MPI_VENC_SetFrameRate(int c, const VENC_FRAME_RATE_S *rate) {
    say("VENC_SetFrameRate %d %d %d\n", c, rate->SrcFrmRate, rate->DstFrmRate);
    venc[c].fps = rate->DstFrmRate;
    return 0;
}
int AW_MPI_VENC_RequestIDR(int c, int now) {
    if (venc[c].frames <= 5) say("VENC_RequestIDR %d %d\n", c, now);
    venc[c].key = 1;
    return 0;
}

static int aenc[32], sounds;

static unsigned char h264[] = {
    0, 0, 0, 1, 0x67, 0x4d, 0x00, 0x33, 0x96, 0x54, 0x02, 0x80, 0x2d, 0x93, 0x70, 0x50, 0x60, 0x50, 0x20, 0,
    0, 0, 1, 0x68, 0xee, 0x3c, 0x80};
static unsigned char h265[] = {
    0, 0, 0, 1, 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0, 0, 3, 0, 0, 3, 0, 0, 3, 0, 0, 3, 0, 0xba, 0xac, 0x09,
    0, 0, 0, 1, 0x42, 0x01, 0x01, 0x01, 0x60, 0, 0, 3, 0, 0, 3, 0, 0, 3, 0, 0, 3, 0, 0xba, 0xa0, 0x02, 0x80, 0x80, 0x2d,
    0x1f, 0xe5, 0xae, 0xe4, 0x48, 0x81, 0x02, 0xfc, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf,
    0x3c, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf, 0x3c, 0xf3, 0xcf, 0x3c, 0xb5, 0x37, 0x05, 0x06, 0x05, 0x00, 0x80,
    0, 0, 0, 1, 0x44, 0x01, 0xc0, 0xf6, 0x88, 0x40, 0x33, 0x24};
int AW_MPI_VENC_GetH264SpsPpsInfo(int c, VencHeaderData *out) {
    say("VENC_GetH264SpsPpsInfo %d\n", c);
    out->pBuffer = h264;
    out->nLength = sizeof h264;
    return 0;
}
int AW_MPI_VENC_GetH265SpsPpsInfo(int c, VencHeaderData *out) {
    say("VENC_GetH265SpsPpsInfo %d\n", c);
    out->pBuffer = h265;
    out->nLength = sizeof h265;
    return 0;
}

int AW_MPI_VENC_GetStream(int c, VENC_STREAM_S *out, int wait) {
    VENC_PACK_S *pack = out->mpPack;
    unsigned char *data = venc[c].data;
    memset(pack, 0, sizeof *pack);
    pack->mpAddr0 = data;
    if (venc[c].type == PT_JPEG) {
        say("VENC_GetStream %d %d\n", c, wait);
        pack->mLen0 = sprintf((char *)data, "whole picture");
        return 0;
    }
    int n = venc[c].frames;
    if (n >= setting("FAKE_FRAMES", 120)) { // Quiet, but still there.
        if (!venc[c].quiet++) quiet("video");
        usleep(20000);
        return 0;
    }
    // Sound begins after exactly 12 pictures, or no two runs would be the same.
    while (c == 0 && n == 12 && aenc[0] && sounds < 2) usleep(2000);
    usleep(1000000 / venc[c].fps / 2); // Twice as fast as real.
    // Start in the middle of a group: a recording must ask for a key frame.
    int key = venc[c].key || (n > 3 && n % 30 == 0), hevc = venc[c].type == PT_H265;
    venc[c].key = 0;
    int size = setting("FAKE_SIZE", 2000) + n % 7 * 100 + key * 3000;
    memcpy(data, "\0\0\0\1", 4);
    data[4] = hevc ? (key ? 0x26 : 0x02) : (key ? 0x65 : 0x41);
    for (int i = 5; i < size; i++) data[i] = 1 + (i * 7 + n) % 250;
    if (hevc) data[5] = 1;
    // The library's buffer is a ring, so a picture can come in two pieces.
    pack->mLen0 = n % 5 == 2 ? size / 3 : size;
    if (n % 5 == 2) {
        pack->mpAddr1 = data + size / 3;
        pack->mLen1 = size - size / 3;
    }
    if (hevc) pack->mDataType.enH265EType = key ? H265E_NALU_ISLICE : H265E_NALU_PSLICE;
    else pack->mDataType.enH264EType = key ? H264E_NALU_ISLICE : H264E_NALU_PSLICE;
    pack->mPTS = 5000000ull + n * 1000000ull / venc[c].fps;
    venc[c].frames++;
    return 0;
}
int AW_MPI_VENC_ReleaseStream(int c, VENC_STREAM_S *s) {
    if (venc[c].type == PT_JPEG) say("VENC_ReleaseStream %d\n", c);
    // Whoever still reads this now reads rubbish.
    memset(venc[c].data, 0xee, s->mpPack->mLen0 + s->mpPack->mLen1);
    return 0;
}

// -- snapshot encoder ---------------------------------------------------------
WITH(VENC_SetJpegParam, const VENC_PARAM_JPEG_S)
WITH(VENC_SetJpegExifInfo, const VENC_EXIFINFO_S)
SIMPLE2(VENC_ForbidDiscardingFrame)
int AW_MPI_VENC_SendFrame(int c, VIDEO_FRAME_INFO_S *frame, int wait) {
    say("VENC_SendFrame %d %d %d\n", c, frame->mId, wait);
    MPP_CHN_S from = {MOD_ID_VENC, 0, c};
    return venc[c].callback.callback(venc[c].callback.cookie, &from, MPP_EVENT_RELEASE_VIDEO_BUFFER, frame);
}
int AW_MPI_VENC_GetJpegThumbBuffer(int c, VENC_JPEG_THUMB_BUFFER_S *out) {
    say("VENC_GetJpegThumbBuffer %d\n", c);
    memset(out, 0, sizeof *out);
    out->ThumbAddrVir = venc[c].data + 6;
    out->ThumbLen = 7;
    return 0;
}

// -- sound --------------------------------------------------------------------
static int sound_in[16], sound_out[16], clocks[16];
WITH(AI_SetPubAttr, const AIO_ATTR_S)
WITH(AO_SetPubAttr, const AIO_ATTR_S)
SIMPLE(AI_Enable)
SIMPLE(AI_Disable)
SIMPLE(AO_Enable)
SIMPLE2(AI_ResetChn)
SIMPLE2(AI_EnableChn)
SIMPLE2(AI_DisableChn)
SIMPLE2(AO_StartChn)
SIMPLE2(AO_StopChn)
#define CREATE(name, used, busy)                 \
    int AW_MPI_##name(int d, int c) {            \
        if (used[c]) return busy;                \
        used[c] = 1;                             \
        say(#name " %d %d\n", d, c);             \
        return 0;                                \
    }
#define DESTROY(name, used)                      \
    int AW_MPI_##name(int d, int c) {            \
        used[c] = 0;                             \
        say(#name " %d %d\n", d, c);             \
        return 0;                                \
    }
CREATE(AI_CreateChn, sound_in, ERR_AI_EXIST)
DESTROY(AI_DestroyChn, sound_in)
CREATE(AO_EnableChn, sound_out, ERR_AO_EXIST)
DESTROY(AO_DisableChn, sound_out)
int AW_MPI_AI_RegisterCallback(int d, int c, MPPCallbackInfo *i) { say("AI_RegisterCallback %d %d\n", d, c); return 0; }
int AW_MPI_AO_RegisterCallback(int d, int c, MPPCallbackInfo *i) { say("AO_RegisterCallback %d %d\n", d, c); return 0; }
int AW_MPI_AI_GetFrame(int d, int c, AUDIO_FRAME_S *f, AEC_FRAME_S *a, int w) { return -1; }
int AW_MPI_AI_ReleaseFrame(int d, int c, AUDIO_FRAME_S *f, AEC_FRAME_S *a) { return -1; }
int AW_MPI_AO_SendFrame(int d, int c, AUDIO_FRAME_S *f, int w) { return -1; }
int AW_MPI_CLOCK_CreateChn(int c, CLOCK_CHN_ATTR_S *a) {
    if (clocks[c]) return ERR_CLOCK_EXIST;
    clocks[c] = 1;
    say("CLOCK_CreateChn %d %u\n", c, a->nWaitMask);
    return 0;
}
int AW_MPI_CLOCK_DestroyChn(int c) { clocks[c] = 0; say("CLOCK_DestroyChn %d\n", c); return 0; }
SIMPLE(CLOCK_Start)
SIMPLE(CLOCK_Stop)
int AW_MPI_AENC_CreateChn(int c, const AENC_CHN_ATTR_S *a) {
    if (aenc[c]) return ERR_AENC_EXIST;
    char text[4096];
    say("AENC_CreateChn %d%s\n", c, words(&a->AeAttr, sizeof a->AeAttr, text));
    aenc[c] = 1;
    sounds = 0;
    return 0;
}
int AW_MPI_AENC_DestroyChn(int c) { say("AENC_DestroyChn %d\n", c); aenc[c] = 0; return 0; }
SIMPLE(AENC_ResetChn)
SIMPLE(AENC_StartRecvPcm)
SIMPLE(AENC_StopRecvPcm)
int AW_MPI_AENC_RegisterCallback(int c, MPPCallbackInfo *i) { say("AENC_RegisterCallback %d\n", c); return 0; }
int AW_MPI_AENC_GetStream(int c, AUDIO_STREAM_S *out, int wait) {
    static unsigned char data[400];
    if (sounds >= setting("FAKE_SOUNDS", 94) || (sounds == 0 && venc[0].frames < 12)) {
        if (sounds && aenc[c]++ == 1) quiet("sound");
        usleep(5000);
        return -1;
    }
    usleep(1024 * 1000 / 48 / 2);
    int size = 200 + sounds % 5 * 10, whole = size;
    // An ADTS header: AAC, 48 kHz, two channels.
    memcpy(data, "\xff\xf1\x4c\x80\0\x1f\xfc", 7);
    data[3] |= whole >> 11;
    data[4] = whole >> 3;
    data[5] |= (whole & 7) << 5;
    for (int i = 7; i < size; i++) data[i] = i + sounds;
    memset(out, 0, sizeof *out);
    out->pStream = data;
    out->mLen = size;
    out->mTimeStamp = 9000000ull + sounds * 1024 * 1000000ull / 48000;
    sounds++;
    return 0;
}
int AW_MPI_AENC_ReleaseStream(int c, AUDIO_STREAM_S *s) { return 0; }
