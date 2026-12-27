// Plays clips and test sounds on emulated ARM with fake media libraries, and
// prints every call to them. The libraries fail at random, clips end at random,
// and the player's thread and its clock only move when this program lets them.
// expected.txt.gz was recorded from the C player.
#define _GNU_SOURCE
#include <ClockCompPortIndex.h>
#include <fcntl.h>
#include <mpi_adec.h>
#include <mpi_ai.h>
#include <mpi_ao.h>
#include <mpi_clock.h>
#include <mpi_demux.h>
#include <mpi_sys.h>
#include <mpi_vdec.h>
#include <mpi_vo.h>
#include <pthread.h>
#include <semaphore.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#include "core/settings.h"
#include "player/media.h"
#include "player/wav_test.h"

setting_t g_setting;
static int wrong;
static unsigned state;
static unsigned next(unsigned below) {
    state = state * 1103515245 + 12345;
    return (state >> 16) % below;
}
static void say(const char *format, ...) {
    va_list args;
    va_start(args, format);
    vprintf(format, args);
    va_end(args);
    putchar('\n');
}
static void fault(const char *what, int channel) { say("WRONG: %s %d", what, channel), wrong++; }
static unsigned hash(const void *data, size_t size) {
    unsigned h = 2166136261u;
    for (size_t i = 0; i < size; i++) h = (h ^ ((const uint8_t *)data)[i]) * 16777619;
    return h;
}
// Every 32-bit word that is not zero, with its place.
static void words(const char *what, const void *data, size_t size) {
    printf("%s", what);
    for (size_t i = 0; i < size / 4; i++)
        if (((const unsigned *)data)[i]) printf(" %zu:%x", i, ((const unsigned *)data)[i]);
    putchar('\n');
}
int log_printf(const char *file, const char *func, int line, const int level, const char *format, ...) { return 0; }
void log_line(const char *file, const char *func, int line, int level, const char *text) {}
void dvr_mute_live_audio(void) { say("live audio off"); }
void dvr_restore_live_audio(void) { say("live audio on"); }
void dvr_set_dvr_audio_volume(uint8_t volume) { say("volume %d", volume); }
void Display_UI() { say("panel as before"); }
bool Display_Playback(int fps) { return say("panel for %d", fps), fps >= 50; }

// Threads and time. At most one other thread, and it only runs in pass().
static sem_t go, back;
static bool has_thread, sleeps, ending;
static long now, wakes;
static __thread bool other;
int __real_pthread_create(pthread_t *, const pthread_attr_t *, void *(*)(void *), void *);
int __real_pthread_join(pthread_t, void **);
static struct {
    void *(*function)(void *);
    void *argument;
} job;
static void *body(void *unused) {
    other = true;
    while (sem_wait(&go)) {}
    void *result = job.function(job.argument);
    has_thread = false;
    sem_post(&back);
    return result;
}
static void turn(void) {
    sem_post(&go);
    while (sem_wait(&back)) {}
}
int __wrap_pthread_create(pthread_t *id, const pthread_attr_t *attributes, void *(*function)(void *), void *argument) {
    job.function = function, job.argument = argument;
    if (has_thread) fault("two threads", 0);
    has_thread = true, ending = false;
    int result = __real_pthread_create(id, attributes, body, NULL);
    wakes = now;
    return result;
}
int __wrap_pthread_join(pthread_t id, void **result) {
    ending = true;
    while (has_thread) turn();
    return __real_pthread_join(id, result);
}
static void sleep_us(long us) {
    if (!other) {
        say("sleep %ld", us);
        now += us;
        return;
    }
    wakes = now + us;
    sem_post(&back);
    while (sem_wait(&go)) {}
}
int __wrap_usleep(useconds_t us) { return sleep_us(us), 0; }
int __wrap_nanosleep(const struct timespec *t, struct timespec *rest) { return sleep_us(t->tv_sec * 1000000 + t->tv_nsec / 1000), 0; }
int __wrap_clock_nanosleep(clockid_t c, int flags, const struct timespec *t, struct timespec *rest) { return __wrap_nanosleep(t, rest); }
int __wrap_clock_gettime(clockid_t clock, struct timespec *t) { return t->tv_sec = 1000 + now / 1000000, t->tv_nsec = now % 1000000 * 1000, 0; }
static void pass(long us) {
    const long end = now + us;
    while (has_thread && wakes <= end) now = wakes, turn();
    now = end;
}

// What is open. Channels below `busy` belong to somebody else.
enum { DEMUX, CLOCK, VDEC, ADEC, LAYER, VO, AO, AI, DEVICES, KINDS };
static const char *const names[] = {"demux", "clock", "vdec", "adec", "layer", "vo", "ao", "ai", "device"};
enum { VO_DEVICE, AO_DEVICE, AI_DEVICE, OUTSIDE, SYSTEM };
static bool opened[KINDS][64];
static int busy[KINDS];
static MPPCallbackInfo callbacks[KINDS];
static MPP_CHN_S sources[KINDS];
static bool calm; // Nothing fails.
static ERRORTYPE open_one(int kind, int channel, int exists) {
    ERRORTYPE result = channel < busy[kind] ? exists : !calm && !next(25) ? FAILURE : SUCCESS;
    say("open %s %d: %x", names[kind], channel, result);
    if (!result && opened[kind][channel]) fault("opened twice", channel);
    if (!result) opened[kind][channel] = true;
    return result;
}
static ERRORTYPE close_one(int kind, int channel) {
    say("close %s %d", names[kind], channel);
    if (channel < 0 || !opened[kind][channel]) return fault("closed but not open", channel), FAILURE;
    callbacks[kind].callback = NULL;
    return opened[kind][channel] = false, SUCCESS;
}
static ERRORTYPE use(int kind, int channel, int transition, const char *what, int value) {
    ERRORTYPE result = calm || next(8) ? SUCCESS : next(2) ? transition : FAILURE;
    say("%s %d %s %d: %x", names[kind], channel, what, value, result);
    if (channel < 0 || !opened[kind][channel]) fault("used but not open", channel);
    return result;
}
static ERRORTYPE listen(int kind, int module, int device, int channel, MPPCallbackInfo *info) {
    if (channel < 0 || !opened[kind][channel]) fault("callback for one that is not open", channel);
    callbacks[kind] = *info;
    sources[kind] = (MPP_CHN_S){module, device, channel};
    return SUCCESS;
}
static void event(int kind, MPP_EVENT_TYPE what) {
    if (!callbacks[kind].callback) return;
    say("event of %s: %d", names[kind], what);
    if (callbacks[kind].callback(callbacks[kind].cookie, &sources[kind], what, NULL)) fault("callback", kind);
}
static ERRORTYPE on(int device) {
    say("on %d", device);
    if (opened[DEVICES][device]) fault("turned on twice", device);
    return opened[DEVICES][device] = true, SUCCESS;
}
static ERRORTYPE off(int device) {
    say("off %d", device);
    if (!opened[DEVICES][device]) fault("turned off but not on", device);
    return opened[DEVICES][device] = false, SUCCESS;
}
static void all_closed(void) {
    for (int kind = 0; kind < KINDS; kind++)
        for (int i = 0; i < 64; i++)
            if (opened[kind][i]) fault(names[kind], i), opened[kind][i] = false;
    memset(callbacks, 0, sizeof(callbacks));
    int fd = open("/dev/null", O_RDONLY);
    static int usual;
    if (!usual) usual = fd;
    if (fd != usual) fault("file left open", fd);
    close(fd);
    while (fd > usual) close(--fd);
}

// The system.
ERRORTYPE AW_MPI_SYS_SetConf(const MPP_SYS_CONF_S *conf) { return say("align %d", conf->nAlignWidth), SUCCESS; }
ERRORTYPE AW_MPI_SYS_Init() { return on(SYSTEM); }
ERRORTYPE AW_MPI_SYS_Exit() { return off(SYSTEM); }
ERRORTYPE AW_MPI_SYS_Bind(MPP_CHN_S *from, MPP_CHN_S *to) {
    say("bind %d %d %d to %d %d %d", from->mModId, from->mDevId, from->mChnId, to->mModId, to->mDevId, to->mChnId);
    if (from->mChnId < 0 || to->mChnId < 0) fault("bound to nothing", 0);
    return SUCCESS;
}
// Demuxer and clock.
static DEMUX_MEDIA_INFO_S media_info;
ERRORTYPE AW_MPI_DEMUX_CreateChn(DEMUX_CHN c, const DEMUX_CHN_ATTR_S *a) {
    say("demux attributes %d %d %d %d %d", a->mStreamType, a->mSourceType, a->mSourceUrl != NULL, fcntl(a->mFd, F_GETFD) >= 0, a->mDemuxDisableTrack);
    return open_one(DEMUX, c, ERR_DEMUX_EXIST);
}
ERRORTYPE AW_MPI_DEMUX_DestroyChn(DEMUX_CHN c) { return close_one(DEMUX, c); }
ERRORTYPE AW_MPI_DEMUX_RegisterCallback(DEMUX_CHN c, MPPCallbackInfo *i) { return listen(DEMUX, MOD_ID_DEMUX, 0, c, i); }
ERRORTYPE AW_MPI_DEMUX_GetMediaInfo(DEMUX_CHN c, DEMUX_MEDIA_INFO_S *info) { return *info = media_info, calm || next(20) ? SUCCESS : FAILURE; }
ERRORTYPE AW_MPI_DEMUX_Start(DEMUX_CHN c) { return use(DEMUX, c, 7, "start", 0); }
ERRORTYPE AW_MPI_DEMUX_Stop(DEMUX_CHN c) { return use(DEMUX, c, 7, "stop", 0); }
ERRORTYPE AW_MPI_DEMUX_Pause(DEMUX_CHN c) { return use(DEMUX, c, 7, "pause", 0); }
ERRORTYPE AW_MPI_DEMUX_Seek(DEMUX_CHN c, int ms) { return use(DEMUX, c, 7, "seek", ms); }
ERRORTYPE AW_MPI_CLOCK_CreateChn(CLOCK_CHN c, CLOCK_CHN_ATTR_S *a) { return say("clock waits for %x", a->nWaitMask), open_one(CLOCK, c, ERR_CLOCK_EXIST); }
ERRORTYPE AW_MPI_CLOCK_DestroyChn(CLOCK_CHN c) { return close_one(CLOCK, c); }
ERRORTYPE AW_MPI_CLOCK_Start(CLOCK_CHN c) { return use(CLOCK, c, 7, "start", 0); }
ERRORTYPE AW_MPI_CLOCK_Stop(CLOCK_CHN c) { return use(CLOCK, c, 7, "stop", 0); }
ERRORTYPE AW_MPI_CLOCK_Pause(CLOCK_CHN c) { return use(CLOCK, c, ERR_CLOCK_INCORRECT_STATE_TRANSITION, "pause", 0); }
ERRORTYPE AW_MPI_CLOCK_Seek(CLOCK_CHN c) { return use(CLOCK, c, 7, "seek", 0); }
ERRORTYPE AW_MPI_CLOCK_GetCurrentMediaTime(CLOCK_CHN c, int *ms) {
    ERRORTYPE result = use(CLOCK, c, 7, "time", 0);
    if (!result) *ms = now / 1000;
    return result;
}
// Video.
#define FOUR(name, kind, transition)                                                                        \
    ERRORTYPE AW_MPI_##name##_StartRecvStream(int c) { return use(kind, c, transition, "start", 0); }       \
    ERRORTYPE AW_MPI_##name##_StopRecvStream(int c) { return use(kind, c, transition, "stop", 0); }         \
    ERRORTYPE AW_MPI_##name##_Pause(int c) { return use(kind, c, transition, "pause", 0); }                 \
    ERRORTYPE AW_MPI_##name##_Seek(int c) { return use(kind, c, transition, "seek", 0); }                   \
    ERRORTYPE AW_MPI_##name##_SetStreamEof(int c, BOOL e) { return use(kind, c, transition, "end", e); }    \
    ERRORTYPE AW_MPI_##name##_DestroyChn(int c) { return close_one(kind, c); }                              \
    ERRORTYPE AW_MPI_##name##_RegisterCallback(int c, MPPCallbackInfo *i) { return listen(kind, MOD_ID_##name, 0, c, i); }
FOUR(VDEC, VDEC, ERR_VDEC_INCORRECT_STATE_TRANSITION)
FOUR(ADEC, ADEC, 7)
ERRORTYPE AW_MPI_VDEC_CreateChn(VDEC_CHN c, const VDEC_CHN_ATTR_S *a) { return words("vdec attributes", a, sizeof(*a)), open_one(VDEC, c, ERR_VDEC_EXIST); }
ERRORTYPE AW_MPI_ADEC_CreateChn(ADEC_CHN c, const ADEC_CHN_ATTR_S *a) { return words("adec attributes", a, sizeof(*a)), open_one(ADEC, c, ERR_ADEC_EXIST); }
ERRORTYPE AW_MPI_VO_Enable(VO_DEV d) { return on(VO_DEVICE); }
ERRORTYPE AW_MPI_VO_Disable(VO_DEV d) { return off(VO_DEVICE); }
ERRORTYPE AW_MPI_VO_AddOutsideVideoLayer(VO_LAYER l) { return say("outside %d", l), on(OUTSIDE); }
ERRORTYPE AW_MPI_VO_RemoveOutsideVideoLayer(VO_LAYER l) { return say("outside %d", l), off(OUTSIDE); }
ERRORTYPE AW_MPI_VO_EnableVideoLayer(VO_LAYER l) { return open_one(LAYER, l, 9); }
ERRORTYPE AW_MPI_VO_DisableVideoLayer(VO_LAYER l) { return close_one(LAYER, l); }
ERRORTYPE AW_MPI_VO_GetPubAttr(VO_DEV d, VO_PUB_ATTR_S *a) { return memset(a, 0x11, sizeof(*a)), SUCCESS; }
ERRORTYPE AW_MPI_VO_SetPubAttr(VO_DEV d, const VO_PUB_ATTR_S *a) { return words("vo device", a, sizeof(*a)), SUCCESS; }
ERRORTYPE AW_MPI_VO_GetVideoLayerAttr(VO_LAYER l, VO_VIDEO_LAYER_ATTR_S *a) { return memset(a, 0x22, sizeof(*a)), SUCCESS; }
ERRORTYPE AW_MPI_VO_SetVideoLayerAttr(VO_LAYER l, const VO_VIDEO_LAYER_ATTR_S *a) { return words("layer attributes", a, sizeof(*a)), SUCCESS; }
static int layer_of_vo;
static int in_layer(int layer) {
    if (layer < 0 || !opened[LAYER][layer]) fault("layer is not open", layer);
    return layer_of_vo = layer;
}
ERRORTYPE AW_MPI_VO_EnableChn(VO_LAYER l, VO_CHN c) { return in_layer(l), open_one(VO, c, ERR_VO_CHN_NOT_DISABLE); }
ERRORTYPE AW_MPI_VO_DisableChn(VO_LAYER l, VO_CHN c) { return in_layer(l), close_one(VO, c); }
ERRORTYPE AW_MPI_VO_RegisterCallback(VO_LAYER l, VO_CHN c, MPPCallbackInfo *i) { return listen(VO, MOD_ID_VOU, in_layer(l), c, i); }
#define VO_USE(what, value) (in_layer(l), use(VO, c, ERR_VO_CHN_INCORRECT_STATE_TRANSITION, what, value))
ERRORTYPE AW_MPI_VO_SetChnDispBufNum(VO_LAYER l, VO_CHN c, unsigned int n) { return VO_USE("buffers", n); }
ERRORTYPE AW_MPI_VO_StartChn(VO_LAYER l, VO_CHN c) { return VO_USE("start", 0); }
ERRORTYPE AW_MPI_VO_StopChn(VO_LAYER l, VO_CHN c) { return VO_USE("stop", 0); }
ERRORTYPE AW_MPI_VO_PauseChn(VO_LAYER l, VO_CHN c) { return VO_USE("pause", 0); }
ERRORTYPE AW_MPI_VO_Seek(VO_LAYER l, VO_CHN c) { return VO_USE("seek", 0); }
ERRORTYPE AW_MPI_VO_SetStreamEof(VO_LAYER l, VO_CHN c, BOOL e) { return VO_USE("end", e); }
// Sound out. It plays from the caller's memory until the channel is stopped.
static struct {
    const void *data;
    unsigned size, hash;
} frames[4096];
static int queued;
ERRORTYPE AW_MPI_AO_SetPubAttr(AUDIO_DEV d, const AIO_ATTR_S *a) { return words("ao attributes", a, sizeof(*a)), SUCCESS; }
ERRORTYPE AW_MPI_AO_Enable(AUDIO_DEV d) { return on(AO_DEVICE); }
ERRORTYPE AW_MPI_AO_Disable(AUDIO_DEV d) { return off(AO_DEVICE); }
ERRORTYPE AW_MPI_AO_EnableChn(AUDIO_DEV d, AO_CHN c) { return open_one(AO, c, ERR_AO_EXIST); }
ERRORTYPE AW_MPI_AO_DisableChn(AUDIO_DEV d, AO_CHN c) { return close_one(AO, c); }
ERRORTYPE AW_MPI_AO_RegisterCallback(AUDIO_DEV d, AO_CHN c, MPPCallbackInfo *i) { return listen(AO, MOD_ID_AO, 0, c, i); }
ERRORTYPE AW_MPI_AO_StartChn(AUDIO_DEV d, AO_CHN c) { return queued = 0, use(AO, c, 7, "start", 0); }
ERRORTYPE AW_MPI_AO_StopChn(AUDIO_DEV d, AO_CHN c) {
    for (int i = 0; i < queued; i++)
        if (hash(frames[i].data, frames[i].size) != frames[i].hash) fault("sound changed while it played", i);
    return queued = 0, use(AO, c, 7, "stop", 0);
}
ERRORTYPE AW_MPI_AO_PauseChn(AUDIO_DEV d, AO_CHN c) { return use(AO, c, 7, "pause", 0); }
ERRORTYPE AW_MPI_AO_Seek(AUDIO_DEV d, AO_CHN c) { return use(AO, c, 7, "seek", 0); }
ERRORTYPE AW_MPI_AO_SetStreamEof(AUDIO_DEV d, AO_CHN c, BOOL e, BOOL drain) { return use(AO, c, 7, "end", e * 10 + drain); }
ERRORTYPE AW_MPI_AO_SendFrame(AUDIO_DEV d, AO_CHN c, AUDIO_FRAME_S *f, int ms) {
    if (!opened[AO][c]) fault("sound to a closed channel", c);
    frames[queued].data = f->mpAddr, frames[queued].size = f->mLen, frames[queued].hash = hash(f->mpAddr, f->mLen);
    say("sound %d %d %d, %u bytes %x, number %u at %llu, wait %d", f->mSamplerate, f->mBitwidth, f->mSoundmode, f->mLen, frames[queued].hash, f->mSeq, f->mTimeStamp, ms);
    queued++;
    now += 100;
    return SUCCESS;
}
// Sound in.
static uint8_t sound[8192];
static bool lent;
ERRORTYPE AW_MPI_AI_SetPubAttr(AUDIO_DEV d, const AIO_ATTR_S *a) { return words("ai attributes", a, sizeof(*a)), SUCCESS; }
ERRORTYPE AW_MPI_AI_Enable(AUDIO_DEV d) { return on(AI_DEVICE); }
ERRORTYPE AW_MPI_AI_Disable(AUDIO_DEV d) { return off(AI_DEVICE); }
ERRORTYPE AW_MPI_AI_CreateChn(AUDIO_DEV d, AI_CHN c) { return open_one(AI, c, ERR_AI_EXIST); }
ERRORTYPE AW_MPI_AI_DestroyChn(AUDIO_DEV d, AI_CHN c) { return close_one(AI, c); }
ERRORTYPE AW_MPI_AI_EnableChn(AUDIO_DEV d, AI_CHN c) { return use(AI, c, 7, "on", 0); }
ERRORTYPE AW_MPI_AI_DisableChn(AUDIO_DEV d, AI_CHN c) { return use(AI, c, 7, "off", 0); }
ERRORTYPE AW_MPI_AI_ResetChn(AUDIO_DEV d, AI_CHN c) { return use(AI, c, 7, "reset", 0); }
ERRORTYPE AW_MPI_AI_GetFrame(AUDIO_DEV d, AI_CHN c, AUDIO_FRAME_S *f, AEC_FRAME_S *a, int ms) {
    if (lent) fault("two pieces of sound at once", c);
    if (!next(150)) return FAILURE;
    memset(f, 0, sizeof(*f));
    f->mLen = next(10) ? 4096 : next(2048) * 4;
    for (unsigned i = 0; i < f->mLen; i++) sound[i] = next(256);
    f->mpAddr = next(50) ? sound : NULL;
    if (!f->mpAddr) f->mLen = 0;
    f->mId = next(1000);
    now += 21333;
    return lent = true, SUCCESS;
}
ERRORTYPE AW_MPI_AI_ReleaseFrame(AUDIO_DEV d, AI_CHN c, AUDIO_FRAME_S *f, AEC_FRAME_S *a) {
    if (!lent) fault("sound given back twice", c);
    return memset(sound, 0x55, sizeof(sound)), lent = false, SUCCESS;
}

// Files.
static const char clip[] = "/tmp/clip.ts", wav[] = "/tmp/test.wav";
static void write_clip(void) {
    static uint8_t data[188 * 3000 + 400];
    static const int ticks[] = {3750, 3600, 3003, 3000, 1800, 1500, 1501, 1000, 750, 90, 9000, 0};
    size_t size = next(8) ? 0 : next(180);
    for (size_t i = 0; i < size; i++) data[i] = next(256);
    int packets = next(6) ? 200 + next(1500) : next(20), tick = ticks[next(12)], every = 1 + next(30);
    uint64_t pts = next(3) ? 1000 : (1ull << 33) - 20000;
    for (int i = 0; i < packets; i++, size += 188) {
        uint8_t *p = data + size;
        for (int k = 0; k < 188; k++) p[k] = next(200);
        p[0] = 0x47, p[1] = 0, p[3] = 0x10;
        if (i % every) continue;
        p[1] = 0x40;
        uint8_t *q = p + 4;
        if (!next(3)) p[3] = 0x30, *q = next(next(10) ? 160 : 184), q += 1 + *q;
        if (q + 14 > p + 188) continue;
        uint64_t t = pts + (i / every % 3 == 1 ? 2 * tick : i / every % 3 == 2 ? -tick : 0); // B frames.
        pts += tick;
        q[0] = 0, q[1] = 0, q[2] = 1, q[3] = next(6) ? 0xe0 + next(16) : 0xc0, q[7] = next(9) ? 0x80 : 0;
        q[9] = 0x21 | (t >> 29 & 14), q[10] = t >> 22, q[11] = 1 | t >> 14, q[12] = t >> 7, q[13] = 1 | t << 1;
    }
    if (!next(8)) data[188 * next(200) + 188] = 0;
    if (!next(6)) size -= next(size < 188 ? 1 + size : 188);
    FILE *f = fopen(clip, "wb");
    fwrite(data, 1, size, f);
    fclose(f);
}
static void put(uint8_t **at, const char *text, int bytes, unsigned value) {
    for (; *text; text++) *(*at)++ = *text;
    for (; bytes--; value >>= 8) *(*at)++ = value;
}
static void write_wav(void) {
    static const int rates[] = {8000, 16000, 22050, 44100, 48000};
    static uint8_t data[200000];
    uint8_t *at = data;
    int channels = next(12) ? 1 + next(2) : next(5), rate = rates[next(5)], length = next(10) ? next(90000) : next(8), extra = next(4) ? 0 : 2;
    put(&at, next(20) ? "RIFF" : "RIFX", 4, length + 36);
    put(&at, next(20) ? "WAVE" : "AVI ", 0, 0);
    if (!next(4)) {
        int odd = next(30);
        put(&at, "LIST", 4, odd);
        at += (odd + 1) & ~1;
    }
    if (next(20)) {
        put(&at, "fmt ", 4, next(20) ? 16 + extra : 14);
        put(&at, "", 2, next(20) ? 1 : 3), put(&at, "", 2, channels), put(&at, "", 4, rate), put(&at, "", 4, rate * channels * 2);
        put(&at, "", 2, channels * 2), put(&at, "", 2, next(20) ? 16 : 24), put(&at, "", extra, 0);
    }
    put(&at, "data", 4, next(10) ? length : length + next(5000));
    for (int i = 0; i < length; i++) *at++ = next(256);
    if (!next(15)) at = data + next(60);
    FILE *f = fopen(wav, "wb");
    fwrite(data, 1, at - data, f);
    fclose(f);
}

static void notify(media_info_t *info) { say("at %d of %u", (int)info->playing_time, info->duration); }
static void random_info(void) {
    memset(&media_info, 0, sizeof(media_info));
    media_info.mDuration = next(500000);
    media_info.mVideoNum = 1;
    media_info.mVideoIndex = !next(30);
    media_info.mVideoStreamInfo[0].mCodecType = next(2) ? PT_H264 : PT_H265;
    media_info.mVideoStreamInfo[0].mWidth = next(2) ? 1920 : 1280;
    media_info.mVideoStreamInfo[0].mHeight = next(2) ? 1080 : 720;
    media_info.mVideoStreamInfo[0].mFrameRate = next(3) ? 0 : next(130000);
    media_info.mAudioNum = next(3);
    media_info.mAudioIndex = media_info.mAudioNum ? next(20) ? next(media_info.mAudioNum) : 2 : 0;
    for (int i = 0; i < 2; i++) {
        DEMUX_AUDIO_STREAM_INFO_S *a = &media_info.mAudioStreamInfo[i];
        a->mCodecType = PT_AACLC, a->mChannelNum = 1 + next(2), a->mBitsPerSample = 16, a->mSampleRate = next(3) ? 48000 - i * 3900 : 0;
    }
    media_info.mSubtitleNum = !next(10);
    media_info.mSubtitleIndex = !next(4);
}
static void play_clip(void) {
    write_clip();
    random_info();
    g_setting.record.dvr_audio_volume = next(100);
    media_t *media = media_instantiate(next(25) ? (char *)clip : "/tmp/none.ts", notify);
    say(media ? "ready" : "refused");
    if (!media) return;
    media_control(media, &(player_cmd_t){.opt = PLAYER_START});
    for (int left = 5 + next(25); left--;) {
        switch (next(9)) {
        case 0: event(DEMUX, MPP_EVENT_NOTIFY_EOF); break;
        case 1: event(VDEC, MPP_EVENT_NOTIFY_EOF); break;
        case 2: next(2) ? event(VO, MPP_EVENT_NOTIFY_EOF) : event(VO, MPP_EVENT_RENDERING_START); break;
        case 3: event(ADEC, MPP_EVENT_NOTIFY_EOF); break;
        case 4: event(AO, MPP_EVENT_NOTIFY_EOF); break;
        case 5:
        case 6: {
            player_cmd_t command = {.opt = next(7), .params = next(500000)};
            say("command %d", command.opt);
            media_control(media, &command);
            break;
        }
        default: pass(next(400) * 1000);
        }
    }
    media_exit(media);
}
// Not in expected.txt.gz: the C player divided by this rate and crashed.
static void refuse_rate_0(void) {
    static const unsigned char file[] = "RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\1\0\2\0\0\0\0\0\0\0\0\0\4\0\x10\0data\4\0\0\0\1\0\1";
    memset(busy, 0, sizeof(busy));
    FILE *f = fopen(wav, "wb");
    fwrite(file, 1, sizeof(file), f);
    fclose(f);
    if (wav_test_play(wav) != -1) fault("a sound without a rate was played", 0);
}

static void record_sound(void) {
    const char *path = next(10) ? "/tmp/new.wav" : "/tmp/none/new.wav";
    unlink("/tmp/new.wav");
    say("recorded: %d", wav_test_record(path, 1 + next(3)));
    static uint8_t data[1000000];
    FILE *f = fopen("/tmp/new.wav", "rb");
    size_t size = f ? fread(data, 1, sizeof(data), f) : 0;
    if (f) fclose(f);
    words("file", data, size < 44 ? size : 44);
    say("%zu bytes %x", size, hash(data, size));
}

int main(void) {
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    sem_init(&go, 0, 0), sem_init(&back, 0, 0);
    all_closed();
    for (int story = 1; story <= 600; story++) {
        say("== story %d", story);
        state = story * 7919;
        calm = next(3);
        for (int kind = 0; kind < DEVICES; kind++) busy[kind] = next(4) ? 0 : next(3);
        if (!next(40)) busy[next(DEVICES)] = 64;
        const int what = next(5);
        if (what < 3) play_clip();
        else if (what == 3) write_wav(), say("played: %d", wav_test_play(next(30) ? wav : "/tmp/none.wav"));
        else record_sound();
        all_closed();
        if (has_thread) fault("the thread still runs", 0);
    }
    refuse_rate_0();
    fflush(stdout);
    fprintf(stderr, "%d faults\n", wrong);
    return wrong != 0;
}
