// A packet can name rows that no screen has. They must not end up in other
// variables.
#include <assert.h>
#include <stdio.h>

#include "core/msp_displayport.h"
#include "core/osd.h"

static int updates;
void osd_signal_update(void) { updates++; }
void load_fc_osd_font(uint8_t large) {}

int main(void) {
    for (int resolution = 0; resolution < 4; resolution++) {
        for (int row = 0; row < 32; row++) {
            for (int twice = 0; twice < 2; twice++) {
                // An empty row, with checksums.
                uint8_t packet[14] = {HEADER0, HEADER1, resolution << 5 | row, 8}, xor = 0, crc = 0;
                for (int i = 0; i < 12; i++) {
                    xor ^= packet[i];
                    crc ^= packet[i];
                    for (int bit = 0; bit < 8; bit++)
                        crc = crc & 0x80 ? crc << 1 ^ 0xd5 : crc << 1;
                }
                packet[12] = xor;
                packet[13] = crc;
                if (packet[2] == 0xff) continue; // That is a settings packet.
                clear_screen();
                fc_osd[row % HD_VMAX][0] = 'A';
                updates = 0;
                recive_one_frame(packet, sizeof(packet));
                const int shown = osd_resolution == HD_3016 ? row + 1 : row;
                assert(updates == (shown < HD_VMAX));
                assert(shown >= HD_VMAX || fc_osd[shown][0] == ' ');
            }
        }
    }
    puts("osd: rows outside of the screen are ignored");
    return 0;
}
