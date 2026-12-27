// The radio changes the channel while the main thread, which holds the mutex of
// LVGL, switches the backpack off. Neither may wait for the other for ever.
#define main session
#include "session.c"
#undef main

#include <assert.h>
#include <unistd.h>

// To channel R1 and to R2: MSP_SET_BAND_CHAN with 32 and 33.
static void ask(int channel) {
    uint8_t data[] = {'$', 'X', '<', 0, MSP_SET_BAND_CHAN & 0xff, MSP_SET_BAND_CHAN >> 8, 1, 0, channel, 0};
    for (int i = 3; i < 9; i++) {
        data[9] ^= data[i];
        for (int bit = 0; bit < 8; bit++) data[9] = data[9] & 0x80 ? data[9] << 1 ^ 0xd5 : data[9] << 1;
    }
    uart_send(3, data, sizeof(data));
    pause_ms(100);
}

int main(void) {
    tracing = false;
    alarm(10); // a freeze ends the test
    g_source_info.source = SOURCE_HDZERO;
    g_app_state = APP_STATE_VIDEO;
    g_setting.scan.channel = 5;
    gpio_init();
    enable_esp32();

    // The main thread is busy for a while: the change waits.
    pthread_mutex_lock(&lvgl_mutex);
    ask(32);
    pause_ms(400);
    assert(g_setting.scan.channel == 5);
    pthread_mutex_unlock(&lvgl_mutex);
    pause_ms(300);
    assert(g_setting.scan.channel == 1);

    // It switches the backpack off: the change is dropped.
    pthread_mutex_lock(&lvgl_mutex);
    ask(33);
    disable_esp32();
    pthread_mutex_unlock(&lvgl_mutex);
    assert(g_setting.scan.channel == 1);

    // Everything works again afterwards.
    enable_esp32();
    ask(33);
    pause_ms(300);
    assert(g_setting.scan.channel == 2);
    disable_esp32();
    puts("switching the backpack off does not freeze the app");
}
