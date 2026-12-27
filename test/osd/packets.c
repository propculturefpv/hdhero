// Sends packets from a video transmitter to the parser, whole and damaged, and
// prints what it made of them. expected/ was recorded from msp_displayport.c.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../drivers/goggles.h"
#include "core/msp_displayport.h"
#include "core/osd.h"

static int updates;
void osd_signal_update(void) { updates++; }
void load_fc_osd_font(uint8_t large) { printf("font %d\n", large); }

static unsigned state = 1;
static unsigned next(unsigned below) {
    state = state * 1103515245 + 12345;
    return (state >> 16) % below;
}

static uint8_t crc8(uint8_t crc, uint8_t byte) {
    crc ^= byte;
    for (int i = 0; i < 8; i++)
        crc = crc & 0x80 ? crc << 1 ^ 0xd5 : crc << 1;
    return crc;
}

// Damage: 0 none, 1 first checksum, 2 second one, 3 cut short.
static void send(uint8_t index, const uint8_t *data, int length, int damage) {
    uint8_t packet[80] = {HEADER0, HEADER1, index, length}, xor = 0, crc = 0;
    memcpy(packet + 4, data, length);
    length += 4;
    for (int i = 0; i < length; i++)
        xor ^= packet[i], crc = crc8(crc, packet[i]);
    packet[length++] = xor ^ (damage == 1);
    packet[length++] = crc ^ (damage == 2);
    if (damage == 3) length -= 1 + next(length - 1);
    // In pieces, as they come from the port.
    for (int sent = 0; sent < length;) {
        int size = 1 + next(length - sent);
        recive_one_frame(packet + sent, size);
        sent += size;
    }
}

static void send_config(int damage) {
    static const uint8_t cameras[] = {0xAA, 0x99, 0x66, 0xCC, 0xEE, 0x55, 0x44, 0x33, 0x77, 0xBB, 0x00};
    static const char *controllers[] = {"BTFL", "INAV", "ARDU", "HDZ"};
    static uint8_t camera, count, controller;
    if (!next(4)) camera = next(sizeof(cameras));
    if (!next(6)) controller = next(4);
    count += next(5) ? 1 : 2;
    uint8_t data[12] = {cameras[camera]};
    memcpy(data + 1, controllers[controller], 4);
    data[5] = count;
    for (int i = 6; i < 11; i++) data[i] = next(256);
    data[11] = (uint8_t[]){0xaa, 0x55, 0}[next(3)];
    send(0xff, data, next(8) ? 12 : 11, damage);
}

static void send_row(int resolution, int row, int damage) {
    uint8_t data[63] = {0};
    const int columns = resolution == HD_5018 ? 50 : 30, masks = resolution == HD_5018 ? 7 : 4;
    const unsigned density = 2 + next(6);
    int texts = 0, length = masks + (resolution == HD_5018 ? 0 : 4);
    for (int i = 0; i < columns; i++)
        if (!next(density) && texts < 40) data[i / 8] |= 1 << i % 8, texts++;
    for (int i = masks; i < length; i++) data[i] = next(2) ? 0 : 1 << next(8);
    texts += (texts + 7) / 8;
    while (texts--) data[length++] = next(256);
    send(resolution << 5 | row, data, length, damage);
}

static void show(void) {
    const camera_video_t camera = camera_video_snapshot();
    printf("camera %d %d fc %s temp %d font %d version %d type %d lock %d osd %d updates %d\n", camera.mode, camera.is_43,
           fc_variant, vtxTempInfo, fontType, vtxVersion, vtxType, vtxFcLock, osd_resolution, updates);
}

static void show_screen(void) {
    for (int row = 0; row < HD_VMAX; row++) {
        for (int column = 0; column < HD_HMAX; column++)
            printf("%x ", fc_osd[row][column]);
        putchar('\n');
    }
}

int main(void) {
    tracing = false;
    clear_screen();
    show();
    // All packets, now and then damaged, with noise in between.
    for (int i = 0; i < 1500; i++) {
        static int resolution;
        const int damage = next(6) ? 0 : 1 + next(3);
        if (!next(60)) resolution = next(4);
        const int last_row = resolution == SD_3016 ? 15 : resolution == HD_3016 ? 16 : 17;
        if (next(3)) send_row(resolution, next(last_row + 1), damage);
        else send_config(damage);
        if (!next(9)) {
            uint8_t noise[] = {next(256), HEADER0, next(256), next(2) ? HEADER0 : 0};
            recive_one_frame(noise, 1 + next(4));
        }
        if (i % 5 == 0) show();
        if (i % 100 == 0) show_screen();
    }
    // The link quality comes from the count in the settings packets of a second.
    lqStatistics();
    for (int second = 0; second < 40; second++) {
        for (int i = next(11); i > 0; i--) send_config(0);
        lqStatistics();
        skip_time(1);
        lqStatistics();
        printf("quality %d\n", link_quality);
    }
}
