// Input for bindings.sh: what the recorder and the clip player need from the
// closed Allwinner libraries and from FFmpeg.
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
#include <mpi_adec.h>
#include <mpi_demux.h>
#include <mpi_vdec.h>
#include <mpi_vo.h>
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
    K_CLOCK_PORT_INDEX_VIDEO = CLOCK_PORT_INDEX_VIDEO,
    K_ERR_ADEC_EXIST = ERR_ADEC_EXIST,
    K_ERR_CLOCK_INCORRECT_STATE_TRANSITION = ERR_CLOCK_INCORRECT_STATE_TRANSITION,
    K_ERR_DEMUX_EXIST = ERR_DEMUX_EXIST,
    K_ERR_VDEC_EXIST = ERR_VDEC_EXIST,
    K_ERR_VO_CHN_NOT_DISABLE = ERR_VO_CHN_NOT_DISABLE,
    K_ADEC_MAX_CHN_NUM = ADEC_MAX_CHN_NUM,
    K_DEMUX_MAX_CHN_NUM = DEMUX_MAX_CHN_NUM,
    K_VDEC_MAX_CHN_NUM = VDEC_MAX_CHN_NUM,
    K_VO_MAX_CHN_NUM = VO_MAX_CHN_NUM,
    K_VO_MAX_LAYER_NUM = VO_MAX_LAYER_NUM,
    K_DEMUX_DISABLE_SUBTITLE_TRACK = DEMUX_DISABLE_SUBTITLE_TRACK,
    K_VO_INTF_BT1120 = VO_INTF_BT1120,
    K_SUCCESS = SUCCESS,
    K_FAILURE = FAILURE,
};
