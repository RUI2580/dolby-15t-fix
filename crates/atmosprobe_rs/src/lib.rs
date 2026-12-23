//! atmosprobe 原生 helper：OpenSL ES 8 声道 48 kHz float 静音探针。
//!
//! 移植自 `app/helper/atmosprobe.c`（73 行），行为逐项对齐：
//! argv 秒数钳制 1..=30（默认 3）、engine 链失败输出 `engine=fail` 退出 2、
//! 正常输出 `create=%u realize=%u buffers=%d seconds=%d`、退出码按 cr/rr 判定。

#![deny(unsafe_code)]

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub mod ffi;

/// C 版 `argc > 1 ? atoi(argv[1]) : 3` + `if (sec < 1 || sec > 30) sec = 3`。
pub fn parse_sec(args: &[String]) -> i32 {
    let sec = args.get(1).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    if !(1..=30).contains(&sec) { 3 } else { sec }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeResult {
    pub create: u32,
    pub realize: u32,
    pub buffers: i32,
    pub seconds: i32,
}

pub fn format_output(r: &ProbeResult) -> String {
    format!(
        "create={} realize={} buffers={} seconds={}",
        r.create, r.realize, r.buffers, r.seconds
    )
}

/// engine_fail → 2；否则 C 版 `cr == SL_RESULT_SUCCESS && rr == SL_RESULT_SUCCESS ? 0 : 1`。
pub fn exit_code(create: u32, realize: u32, engine_fail: bool) -> i32 {
    if engine_fail {
        2
    } else if create == 0 && realize == 0 {
        0
    } else {
        1
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub fn run_atmos_probe(sec: i32) -> Result<ProbeResult, &'static str> {
    use core::ffi::c_void;
    use core::mem::size_of_val;
    use core::sync::atomic::Ordering;
    use ffi::*;

    ffi::DONE.store(0, Ordering::Relaxed);

    let mut e: SLObjectItf = core::ptr::null();
    let mut mix: SLObjectItf = core::ptr::null();
    let mut p: SLObjectItf = core::ptr::null();
    let mut eng: SLEngineItf = core::ptr::null();

    unsafe {
        let ok = slCreateEngine(
            &mut e,
            0,
            core::ptr::null(),
            0,
            core::ptr::null(),
            core::ptr::null(),
        ) == SL_RESULT_SUCCESS
            && (*(*e)).Realize.is_some()
            && (*(*e)).Realize.unwrap()(e, SL_BOOLEAN_FALSE) == SL_RESULT_SUCCESS
            && (*(*e)).GetInterface.is_some()
            && (*(*e)).GetInterface.unwrap()(
                e,
                SL_IID_ENGINE,
                (&mut eng as *mut SLEngineItf).cast(),
            ) == SL_RESULT_SUCCESS
            && (*(*eng)).CreateOutputMix.is_some()
            && (*(*eng)).CreateOutputMix.unwrap()(
                eng,
                &mut mix,
                0,
                core::ptr::null(),
                core::ptr::null(),
            ) == SL_RESULT_SUCCESS
            && (*(*mix)).Realize.is_some()
            && (*(*mix)).Realize.unwrap()(mix, SL_BOOLEAN_FALSE) == SL_RESULT_SUCCESS;
        if !ok {
            if !mix.is_null() && (*(*mix)).Destroy.is_some() {
                (*(*mix)).Destroy.unwrap()(mix);
            }
            if !e.is_null() && (*(*e)).Destroy.is_some() {
                (*(*e)).Destroy.unwrap()(e);
            }
            return Err("engine=fail");
        }

        let loc = SLDataLocator_AndroidSimpleBufferQueue {
            locatorType: SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE,
            numBuffers: 2,
        };
        let fmt = SLAndroidDataFormat_PCM_EX {
            formatType: SL_ANDROID_DATAFORMAT_PCM_EX,
            numChannels: 8,
            sampleRate: SL_SAMPLINGRATE_48,
            bitsPerSample: 32,
            containerSize: 32,
            channelMask: 0xC003F,
            endianness: SL_BYTEORDER_LITTLEENDIAN,
            representation: SL_ANDROID_PCM_REPRESENTATION_FLOAT,
        };
        let mut src = SLDataSource {
            pLocator: (&loc as *const _ as *mut c_void),
            pFormat: (&fmt as *const _ as *mut c_void),
        };
        let lm = SLDataLocator_OutputMix {
            locatorType: SL_DATALOCATOR_OUTPUTMIX,
            outputMix: mix,
        };
        let mut sink = SLDataSink {
            pLocator: (&lm as *const _ as *mut c_void),
            pFormat: core::ptr::null_mut(),
        };
        let ids = [SL_IID_PLAY, SL_IID_ANDROIDSIMPLEBUFFERQUEUE];
        let req = [SL_BOOLEAN_TRUE, SL_BOOLEAN_TRUE];

        let cr = (*(*eng)).CreateAudioPlayer.unwrap()(
            eng,
            &mut p,
            &src,
            &sink,
            2,
            ids.as_ptr(),
            req.as_ptr(),
        );
        src.pLocator = core::ptr::null_mut();
        src.pFormat = core::ptr::null_mut();
        sink.pLocator = core::ptr::null_mut();

        let mut rr = SL_RESULT_UNKNOWN_ERROR;
        if cr == SL_RESULT_SUCCESS {
            rr = (*(*p)).Realize.unwrap()(p, SL_BOOLEAN_FALSE);
            if rr == SL_RESULT_SUCCESS {
                let mut pl: SLPlayItf = core::ptr::null();
                let mut q: SLAndroidSimpleBufferQueueItf = core::ptr::null();
                if (*(*p)).GetInterface.unwrap()(p, SL_IID_PLAY, (&mut pl as *mut SLPlayItf).cast())
                    == SL_RESULT_SUCCESS
                    && (*(*p)).GetInterface.unwrap()(
                        p,
                        SL_IID_ANDROIDSIMPLEBUFFERQUEUE,
                        (&mut q as *mut SLAndroidSimpleBufferQueueItf).cast(),
                    ) == SL_RESULT_SUCCESS
                    && (*(*q)).RegisterCallback.unwrap()(q, cb, core::ptr::null_mut())
                        == SL_RESULT_SUCCESS
                {
                    let enqueue = (*(*q)).Enqueue.unwrap();
                    enqueue(q, BUF.as_ptr().cast(), size_of_val(&BUF) as SLuint32);
                    enqueue(q, BUF.as_ptr().cast(), size_of_val(&BUF) as SLuint32);
                    (*(*pl)).SetPlayState.unwrap()(pl, SL_PLAYSTATE_PLAYING);
                    std::thread::sleep(std::time::Duration::from_secs(sec as u64));
                    (*(*pl)).SetPlayState.unwrap()(pl, SL_PLAYSTATE_STOPPED);
                }
            }
            (*(*p)).Destroy.unwrap()(p);
        }

        let result = ProbeResult {
            create: cr,
            realize: rr,
            buffers: DONE.load(Ordering::Relaxed),
            seconds: sec,
        };
        (*(*mix)).Destroy.unwrap()(mix);
        (*(*e)).Destroy.unwrap()(e);
        Ok(result)
    }
}

#[cfg(not(target_os = "android"))]
pub fn run_atmos_probe(_sec: i32) -> Result<ProbeResult, &'static str> {
    Err("not android")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(args: &[&str]) -> Vec<String> {
        args.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parse_sec_cases() {
        assert_eq!(parse_sec(&s(&[])), 3);
        assert_eq!(parse_sec(&s(&["atmosprobe", "2"])), 2);
        assert_eq!(parse_sec(&s(&["atmosprobe", "0"])), 3);
        assert_eq!(parse_sec(&s(&["atmosprobe", "31"])), 3);
        assert_eq!(parse_sec(&s(&["atmosprobe", "abc"])), 3);
        assert_eq!(parse_sec(&s(&["atmosprobe", "-1"])), 3);
        assert_eq!(parse_sec(&s(&["atmosprobe", "30"])), 30);
    }

    #[test]
    fn format_output_is_byte_exact() {
        let r = ProbeResult {
            create: 0,
            realize: 0,
            buffers: 200,
            seconds: 2,
        };
        assert_eq!(
            format_output(&r),
            "create=0 realize=0 buffers=200 seconds=2"
        );
    }

    #[test]
    fn exit_code_cases() {
        assert_eq!(exit_code(0, 0, false), 0);
        assert_eq!(exit_code(1, 0, false), 1);
        assert_eq!(exit_code(0, 1, false), 1);
        assert_eq!(exit_code(0, 0, true), 2);
    }

    #[cfg(target_os = "android")]
    #[test]
    fn pcm_ex_layout_32_bytes() {
        assert_eq!(core::mem::size_of::<ffi::SLAndroidDataFormat_PCM_EX>(), 32);
        assert_eq!(core::mem::size_of::<ffi::SLObjectItf_>(), 10 * 8);
        assert_eq!(core::mem::size_of::<ffi::SLEngineItf_>(), 15 * 8);
        assert_eq!(core::mem::size_of::<ffi::SLPlayItf_>(), 12 * 8);
        assert_eq!(
            core::mem::size_of::<ffi::SLAndroidSimpleBufferQueueItf_>(),
            4 * 8
        );
    }
}
