// The thread that watches the signals, and the one that watches the card. Each
// stops at the start of every round until the test has changed something.
// expected/threads-* was recorded from thread.c.
#include <semaphore.h>

#include "app.h"

app_state_t g_app_state;
atomic_int g_bootup_sdcard_state;
bool g_sdcard_enable, g_sdcard_ready, g_sdcard_det_req, g_latency_locked;
static sem_t start[2], done[2];
static bool started[2];
static void gate(int which) {
    if (started[which]) sem_post(&done[which]);
    started[which] = true;
    sem_wait(&start[which]);
}
static void round_of(int which) {
    sem_post(&start[which]);
    sem_wait(&done[which]);
}

static atomic_int others;
static void *other(void) {
    others++;
    for (;;) pause_ms(1000);
    return NULL;
}
void *thread_version(void *p) { return other(); }
void *thread_osd(void *p) { return other(); }
void *thread_rtc6715_rssi(void *p) { return other(); }
void *thread_telemetry_srt(void *p) { return other(); }

void fans_auto_ctrl() { gate(0); }
void battery_update() { call("battery"); }
int nct_read_temperature(nct_type_t which) { return call("temperature %d", which), 300 + which * 10; }
static int changes;
int HDZERO_detect() { return changes & 1; }
int AV_in_detect() { return changes >> 1 & 1; }
int HDMI_in_detect() { return changes >> 2 & 1; }
int Get_VideoLatancy_status() { return changes >> 3 & 1; }
void Source_AV_retime(void) { call("retime"); }
void DM5680_req_rssi() { call("ask rssi"); }
void DM5680_req_vldflg() { call("ask"); }
void tune_channel_timer() { call("timer"); }
void scan_core_hdz_bw_tick(void) { call("bandwidth"); }
void scan_core_idle_tick(void) { call("idle"); }
void dvr_cmd(osd_dvr_cmd_t command) { call("dvr %d", command), dvr_is_recording = command == DVR_START; }
void dvr_auto_start(void) { call("dvr auto"), dvr_is_recording = true; }
void dvr_stop_live(void) { call("stop live"); }
static bool space, mounted, repair_invoked, repairing, formatting;
bool dvr_space_allows_start(void) { return call("space %d", space), space; }

bool page_storage_was_sd_repair_invoked() {
    gate(1);
    return repair_invoked;
}
bool page_storage_is_sd_repair_active() { return repairing; }
bool page_storage_is_sd_format_active() { return formatting; }
void page_storage_init_auto_sd_repair() { call("repair"); }
bool sdcard_mounted() { return mounted; }
void sdcard_update_free_size() { call("free size"); }
static void after_boot(void) { call("after boot"); }

static void signals(void) {
    bool valid = false;
    for (int i = 0; i < 12000; i++) {
        if (i % 300 == 0) {
            g_source_info.source = next(5);
            g_app_state = next(5) ? APP_STATE_VIDEO : APP_STATE_MAINMENU;
            g_setting.record.mode_manual = next(5) == 0;
            g_setting.record.stop_delay_seconds = next(3) * 5;
            g_setting.ht.alarm_state = next(3);
            g_sdcard_enable = next(5) != 0;
            space = next(4) != 0;
        }
        changes = next(50) ? 0 : next(8);
        changes |= next(2) << 3;
        if (next(i / 300 % 3 ? 35 : 12) == 0) valid = !valid;
        g_hw_stat.av_valid[0] = g_hw_stat.av_valid[1] = g_hw_stat.hdmiin_valid = rx_status[next(2)].rx_valid = valid;
        if (!valid) rx_status[0].rx_valid = rx_status[1].rx_valid = 0;
        g_hw_stat.av_reinit_req = next(30) == 0;
        g_hw_stat.source_mode = next(4);
        if (next(4) == 0) skip_time(1);
        printf("- source %d changes %d valid %d\n", g_source_info.source, changes, valid);
        round_of(0);
        printf("= %d %d %d latency %d alarm %d recording %d retime %d heat %d %d %d\n", g_source_info.av_in_status,
               g_source_info.av_bay_status, g_source_info.hdmi_in_status, g_latency_locked, g_setting.ht.alarm_on_video,
               dvr_is_recording, g_hw_stat.av_reinit_req, g_temperature.top, g_temperature.left, g_temperature.right);
    }
}

static void card(void) {
    for (int boot = 0; boot < 12; boot++) {
        sdcard_ready_cb = boot % 4 == 3 ? NULL : after_boot;
        g_bootup_sdcard_state = (int[]){1, 0, 1, -1}[boot % 4];
        mounted = boot & 1;
        repair_invoked = false;
        for (int i = 0; i < 300; i++) {
            if (next(12) == 0) repair_invoked = true;
            if (next(12) == 0) mounted = !mounted;
            repairing = next(9) == 0;
            formatting = next(9) == 0;
            g_sdcard_det_req |= next(12) == 0;
            record_pending = next(3) == 0;
            space = next(3) != 0;
            printf("- mounted %d %d %d %d\n", mounted, repair_invoked, repairing, formatting);
            round_of(1);
            printf("= enable %d ready %d ask %d boot %d next %s\n", g_sdcard_enable, g_sdcard_ready, g_sdcard_det_req,
                   g_bootup_sdcard_state,
                   sdcard_ready_cb == page_storage_init_auto_sd_repair ? "repair" : sdcard_ready_cb ? "boot" : "none");
        }
    }
}

int main(void) {
    freeze_time();
    tracing = false;
    setvbuf(stdout, NULL, _IOFBF, 1 << 20);
    g_setting = g_setting_defaults;
    for (int i = 0; i < 2; i++) sem_init(&start[i], 0, 0), sem_init(&done[i], 0, 0);
    printf("threads: %d\n", create_threads());
    while (others < 4 || !started[0] || !started[1]) pause_ms(1);
    signals();
    card();
    fflush(stdout);
    _exit(0);
}
