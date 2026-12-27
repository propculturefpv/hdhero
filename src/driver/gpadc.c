#include "gpadc.h"

#if defined(HDZBOXPRO) || defined(HDZGOGGLE2)

#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

#include <log/log.h>

#include "../core/common.hh"
#include "util/system.h"

void gpadc_init() {
    char buf[128];

    // open gpadc clock
    sprintf(buf, "aww 0x030019ec 0x00010001");
    system_exec(buf);

    // open adc channel 0
    sprintf(buf, "aww 0x05070008 0x00000001");
    system_exec(buf);
}

void gpadc_on(uint8_t is_on) {
    char buf[128];

    if (is_on) {
        sprintf(buf, "aww 0x05070004 0xffbd0000");
    } else {
        sprintf(buf, "aww 0x05070004 0xffbc0000");
    }

    system_exec(buf);
}

int gpdac0_get() {
    char buf[128];

#ifdef EMULATOR_BUILD
    return -1;
#endif

    sprintf(buf, "awr 0x05070080 > %s", ADC0_FILE);
    system(buf);
    usleep(10 * 1000); // 10ms

    FILE *file;
    file = fopen(ADC0_FILE, "r");
    if (file == NULL) {
        LOGI("%s open failed", ADC0_FILE);
        return 1;
    }

    uint32_t addr, reg;

    if (fscanf(file, "read 0x%x:0x%x", &addr, &reg) == 2) {
        fclose(file);
        if (addr == 0x05070080)
            return reg;
        else
            return -1;
    }

    fclose(file);
    return -1;
}

#define GPADC0_DATA_REG 0x05070080

static volatile uint32_t *gpadc0_reg = NULL;

int gpadc_fast_init(void) {
#ifdef EMULATOR_BUILD
    return -1;
#else
    if (gpadc0_reg != NULL) {
        return 0;
    }

    int fd = open("/dev/mem", O_RDONLY | O_SYNC);
    if (fd < 0) {
        LOGI("gpadc: /dev/mem unavailable, using awr fallback");
        return -1;
    }

    long page = sysconf(_SC_PAGESIZE);
    if (page <= 0) {
        page = 4096;
    }
    off_t base = GPADC0_DATA_REG & ~(off_t)(page - 1);

    void *map = mmap(NULL, (size_t)page, PROT_READ, MAP_SHARED, fd, base);
    close(fd);

    if (map == MAP_FAILED) {
        LOGI("gpadc: mmap failed, using awr fallback");
        return -1;
    }

    gpadc0_reg = (volatile uint32_t *)((uint8_t *)map + (GPADC0_DATA_REG - base));
    LOGI("gpadc: fast sampling enabled");
    return 0;
#endif
}

int gpdac0_get_fast(void) {
    if (gpadc0_reg == NULL) {
        return gpdac0_get();
    }
    // The converter is 12 bit; the same masking is implicit in the awr path
    // because gpdac0_get()'s caller scales by 4096.
    return (int)(*gpadc0_reg & 0xfff);
}
#else
void gpadc_init() {}
void gpadc_on(uint8_t is_on) {}
int gpdac0_get() { return -1; }
int gpadc_fast_init(void) { return -1; }
int gpdac0_get_fast(void) { return -1; }
#endif
