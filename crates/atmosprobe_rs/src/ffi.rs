//! 手写 OpenSL ES 1.0.1 / Android NDK 29 FFI 绑定（仅 Android 编译）。
//!
//! 依据：`audir-sles 0.1.0`（docs.rs，rust-bindgen 由 Android NDK `SLES/OpenSLES.h`
//! 与 `SLES/OpenSLES_Android.h` 生成）中的结构体字段顺序与常量值；
//! 行为基线对应 `app/helper/atmosprobe.c`（73 行）。
//! 只声明本探针用到的接口，零第三方依赖。

#![allow(unsafe_code)]
#![allow(non_snake_case)]

use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, Ordering};

pub type SLuint32 = u32;
pub type SLresult = u32;
pub type SLboolean = u32;

pub const SL_RESULT_SUCCESS: SLresult = 0;
pub const SL_RESULT_UNKNOWN_ERROR: SLresult = 14;
pub const SL_BOOLEAN_FALSE: SLboolean = 0;
pub const SL_BOOLEAN_TRUE: SLboolean = 1;

pub const SL_DATALOCATOR_OUTPUTMIX: SLuint32 = 4;
pub const SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE: SLuint32 = 0x8000_07BD;
pub const SL_ANDROID_DATAFORMAT_PCM_EX: SLuint32 = 4;
pub const SL_SAMPLINGRATE_48: SLuint32 = 48_000_000;
pub const SL_BYTEORDER_LITTLEENDIAN: SLuint32 = 2;
pub const SL_ANDROID_PCM_REPRESENTATION_FLOAT: SLuint32 = 3;
pub const SL_PLAYSTATE_STOPPED: SLuint32 = 1;
pub const SL_PLAYSTATE_PLAYING: SLuint32 = 3;

/// UUID 布局与 `SLInterfaceID_` 一致；包一层同步标记便于读取 extern static。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SLInterfaceID_ {
    pub time_low: SLuint32,
    pub time_mid: u16,
    pub time_hi_and_version: u16,
    pub clock_seq: u16,
    pub node: [u8; 6],
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct SLInterfaceID(pub *const SLInterfaceID_);

// SAFETY: OpenSL ES 的 SL_IID_* 是只读全局常量 UUID 指针，进程生命周期内不变。
unsafe impl Sync for SLInterfaceID {}

/// `SLObjectItf_` 10 槽（Destroy 位于索引 6，不是 4）。
#[repr(C)]
pub struct SLObjectItf_ {
    pub Realize: Option<unsafe extern "C" fn(SLObjectItf, SLboolean) -> SLresult>,
    pub Resume: *const c_void,
    pub GetState: *const c_void,
    pub GetInterface:
        Option<unsafe extern "C" fn(SLObjectItf, SLInterfaceID, *mut *mut c_void) -> SLresult>,
    pub RegisterCallback: *const c_void,
    pub AbortAsyncOperation: *const c_void,
    pub Destroy: Option<unsafe extern "C" fn(SLObjectItf)>,
    pub SetPriority: *const c_void,
    pub GetPriority: *const c_void,
    pub SetLossOfControlInterfaces: *const c_void,
}
pub type SLObjectItf = *const *const SLObjectItf_;

/// `SLEngineItf_` 15 槽：CreateAudioPlayer=2，CreateOutputMix=7。
#[repr(C)]
pub struct SLEngineItf_ {
    pub CreateLEDDevice: *const c_void,
    pub CreateVibraDevice: *const c_void,
    pub CreateAudioPlayer: Option<
        unsafe extern "C" fn(
            SLEngineItf,
            *mut SLObjectItf,
            *const SLDataSource,
            *const SLDataSink,
            SLuint32,
            *const SLInterfaceID,
            *const SLboolean,
        ) -> SLresult,
    >,
    pub CreateAudioRecorder: *const c_void,
    pub CreateMidiPlayer: *const c_void,
    pub CreateListener: *const c_void,
    pub Create3DGroup: *const c_void,
    pub CreateOutputMix: Option<
        unsafe extern "C" fn(
            SLEngineItf,
            *mut SLObjectItf,
            SLuint32,
            *const SLInterfaceID,
            *const SLboolean,
        ) -> SLresult,
    >,
    pub CreateMetadataExtractor: *const c_void,
    pub CreateExtensionObject: *const c_void,
    pub QueryNumSupportedInterfaces: *const c_void,
    pub QuerySupportedInterfaces: *const c_void,
    pub QueryNumSupportedExtensions: *const c_void,
    pub QuerySupportedExtension: *const c_void,
    pub IsExtensionSupported: *const c_void,
}
pub type SLEngineItf = *const *const SLEngineItf_;

/// `SLPlayItf_` 12 槽：SetPlayState=0。
#[repr(C)]
pub struct SLPlayItf_ {
    pub SetPlayState: Option<unsafe extern "C" fn(SLPlayItf, SLuint32) -> SLresult>,
    pub GetPlayState: *const c_void,
    pub GetDuration: *const c_void,
    pub GetPosition: *const c_void,
    pub RegisterCallback: *const c_void,
    pub SetCallbackEventsMask: *const c_void,
    pub GetCallbackEventsMask: *const c_void,
    pub SetMarkerPosition: *const c_void,
    pub ClearMarkerPosition: *const c_void,
    pub GetMarkerPosition: *const c_void,
    pub SetPositionUpdatePeriod: *const c_void,
    pub GetPositionUpdatePeriod: *const c_void,
}
pub type SLPlayItf = *const *const SLPlayItf_;

pub type slAndroidSimpleBufferQueueCallback =
    unsafe extern "C" fn(SLAndroidSimpleBufferQueueItf, *mut c_void);

/// `SLAndroidSimpleBufferQueueItf_` 4 槽：Enqueue/Clear/GetState/RegisterCallback。
#[repr(C)]
pub struct SLAndroidSimpleBufferQueueItf_ {
    pub Enqueue: Option<
        unsafe extern "C" fn(SLAndroidSimpleBufferQueueItf, *const c_void, SLuint32) -> SLresult,
    >,
    pub Clear: *const c_void,
    pub GetState: *const c_void,
    pub RegisterCallback: Option<
        unsafe extern "C" fn(
            SLAndroidSimpleBufferQueueItf,
            slAndroidSimpleBufferQueueCallback,
            *mut c_void,
        ) -> SLresult,
    >,
}
pub type SLAndroidSimpleBufferQueueItf = *const *const SLAndroidSimpleBufferQueueItf_;

#[repr(C)]
pub struct SLDataLocator_AndroidSimpleBufferQueue {
    pub locatorType: SLuint32,
    pub numBuffers: SLuint32,
}

#[repr(C)]
pub struct SLDataLocator_OutputMix {
    pub locatorType: SLuint32,
    pub outputMix: SLObjectItf,
}

/// `SLAndroidDataFormat_PCM_EX`：8 × SLuint32 = 32 字节。
#[repr(C)]
pub struct SLAndroidDataFormat_PCM_EX {
    pub formatType: SLuint32,
    pub numChannels: SLuint32,
    pub sampleRate: SLuint32,
    pub bitsPerSample: SLuint32,
    pub containerSize: SLuint32,
    pub channelMask: SLuint32,
    pub endianness: SLuint32,
    pub representation: SLuint32,
}

#[repr(C)]
pub struct SLDataSource {
    pub pLocator: *mut c_void,
    pub pFormat: *mut c_void,
}

#[repr(C)]
pub struct SLDataSink {
    pub pLocator: *mut c_void,
    pub pFormat: *mut c_void,
}

#[link(name = "OpenSLES")]
unsafe extern "C" {
    pub fn slCreateEngine(
        engine: *mut SLObjectItf,
        numOptions: SLuint32,
        pEngineOptions: *const c_void,
        numInterfaces: SLuint32,
        pInterfaceIds: *const SLInterfaceID,
        pInterfaceRequired: *const SLboolean,
    ) -> SLresult;

    pub static SL_IID_ENGINE: SLInterfaceID;
    pub static SL_IID_PLAY: SLInterfaceID;
    pub static SL_IID_ANDROIDSIMPLEBUFFERQUEUE: SLInterfaceID;
}

/// 480 帧 × 8 声道 × 4 字节 = 15360 字节（10 ms 静音）。
pub const BUF_LEN: usize = 480 * 8;
pub static BUF: [f32; BUF_LEN] = [0.0; BUF_LEN];
pub static DONE: AtomicI32 = AtomicI32::new(0);

/// 对应 C 版 `cb`：done++ 并把同一个 static 缓冲重新 Enqueue。
///
/// # Safety
/// 只能由 OpenSL ES 的 BufferQueue 回调线程传入有效 `q`。
pub unsafe extern "C" fn cb(q: SLAndroidSimpleBufferQueueItf, _ctx: *mut c_void) {
    unsafe {
        DONE.fetch_add(1, Ordering::Relaxed);
        if let Some(enqueue) = (*(*q)).Enqueue {
            enqueue(
                q,
                BUF.as_ptr().cast(),
                core::mem::size_of_val(&BUF) as SLuint32,
            );
        }
    }
}

#[cfg(test)]
const _: () = assert!(core::mem::size_of::<SLAndroidDataFormat_PCM_EX>() == 32);
