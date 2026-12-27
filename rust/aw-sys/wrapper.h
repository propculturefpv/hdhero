// Input for bindings.sh: what the recorder needs from the closed Allwinner
// libraries and from FFmpeg.
#include <stdint.h>
#include <linux/videodev2.h>
#include <plat_type.h>
#include <mm_common.h>
#include <mm_comm_vi.h>
#include <mm_comm_venc.h>
#include <mm_comm_rc.h>
#include <mm_comm_aenc.h>
#include <mm_comm_aio.h>
#include <mpi_sys.h>
#include <mpi_vi.h>
#include <mpi_isp.h>
#include <mpi_venc.h>
#include <mpi_ai.h>
#include <mpi_ao.h>
#include <mpi_aenc.h>
#include <mpi_clock.h>
#include <ClockCompPortIndex.h>
#include <libavformat/avformat.h>

// Macros that bindgen cannot evaluate.
enum {
    K_ERR_VENC_EXIST = ERR_VENC_EXIST,
    K_ERR_VI_EXIST = ERR_VI_EXIST,
    K_ERR_AI_EXIST = ERR_AI_EXIST,
    K_ERR_AO_EXIST = ERR_AO_EXIST,
    K_ERR_AENC_EXIST = ERR_AENC_EXIST,
    K_ERR_CLOCK_EXIST = ERR_CLOCK_EXIST,
    K_ERR_VENC_ILLEGAL_PARAM = ERR_VENC_ILLEGAL_PARAM,
    K_MM_INVALID_CHN = MM_INVALID_CHN,
    K_MM_INVALID_DEV = MM_INVALID_DEV,
    K_VENC_MAX_CHN_NUM = VENC_MAX_CHN_NUM,
    K_VIU_MAX_CHN_NUM = VIU_MAX_CHN_NUM,
    K_AIO_MAX_CHN_NUM = AIO_MAX_CHN_NUM,
    K_AENC_MAX_CHN_NUM = AENC_MAX_CHN_NUM,
    K_CLOCK_MAX_CHN_NUM = CLOCK_MAX_CHN_NUM,
    K_V4L2_PIX_FMT_NV21M = V4L2_PIX_FMT_NV21M,
    K_CLOCK_PORT_INDEX_AUDIO = CLOCK_PORT_INDEX_AUDIO,
    K_SUCCESS = SUCCESS,
    K_FAILURE = FAILURE,
};
