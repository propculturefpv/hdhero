#pragma once

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>

#define SD_HMAX    30
#define SD_VMAX    16
#define HD_HMAX    50
#define HD_VMAX    18

#define HEADER0 0x56
#define HEADER1 0x80

typedef enum {
    SD_3016,
    HD_5018,
    HD_3016,
    RES_MAX
} osd_resolution_t;

typedef enum {
    VR_720P50 = 0,
    VR_720P60,
    VR_720P30,
    VR_540P90,
    VR_540P60,
    VR_960x720P60,
    VR_540P90_CROP,
    VR_1080P30,
    VR_1080P24,
    //
    VR_1080P50,
    VR_1080P60
} video_resolution_t;

// Bytes from the transmitter, as they come.
void recive_one_frame(uint8_t *data, uint8_t length);
void clear_screen();
// Call it often. It sets the link quality once a second.
void lqStatistics();

typedef struct {
    video_resolution_t mode;
    uint8_t is_43;
} camera_video_t;

// One coherent configuration packet. Keep the snapshot across blocking work.
camera_video_t camera_video_snapshot(void);
#define CAM_MODE (camera_video_snapshot().mode)
#define cam_4_3 (camera_video_snapshot().is_43)

extern char fc_variant[5];
extern uint8_t link_quality;
extern uint8_t vtxTempInfo; // bit[7]: temp enbale bit[6:0]: temp(0~9)
extern uint8_t fontType;
extern osd_resolution_t osd_resolution;
extern uint8_t vtxVersion;
extern uint8_t vtxType;
extern uint8_t vtxFcLock;

extern uint16_t fc_osd[HD_VMAX][HD_HMAX];

extern uint16_t last_rcv_seconds0;
extern uint16_t last_rcv_seconds1;

#ifdef __cplusplus
}
#endif
