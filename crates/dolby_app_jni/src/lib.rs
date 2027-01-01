//! dolby_app_jni — 手写 JNI 胶水层（零依赖）。
//!
//! 暴露 8 个 dolby_app 纯函数给 LunarisDolby APK（2H-7-10a/b）：
//! - `Java_org_lunaris_dolby_info_AudioNamesNative_codecKind`
//! - `Java_org_lunaris_dolby_headtrack_QuatMathNative_angleBetween`
//! - `Java_org_lunaris_dolby_headtrack_QuatMathNative_conjugateTransform`
//! - `Java_org_lunaris_dolby_headtrack_QuatMathNative_slerp`
//! - `Java_org_lunaris_dolby_headtrack_AxisCalibrationNative_encode`
//! - `Java_org_lunaris_dolby_headtrack_AxisCalibrationNative_decode`
//! - `Java_org_lunaris_dolby_info_AudioFormatNative_compat`
//! - `Java_org_lunaris_dolby_info_AudioFormatNative_resolve`
//!
//! JNI 函数表槽位采用手写偏移：JNI 规范固定 `JNINativeInterface_` 布局
//! （ART 与 HotSpot 一致，ABI 稳定），本文槽位已对 openjdk/jdk master 的
//! `src/java.base/share/native/include/jni.h` 结构逐项程序化计数核验，
//! 并与《JNI Functions》索引表逐一吻合（含 reserved0..3 的 0..3 偏移）。
//! 每个入口均套 `catch_unwind`，Rust panic 不会穿过 `extern "C"` 边界。
//! 非 Android target 下本 crate 为空 lib（cargo test --workspace 不受影响）。

#![deny(unsafe_code)]

#[allow(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    non_camel_case_types,
    private_interfaces
)]
mod jni {
    use std::ffi::{CStr, c_char, c_void};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::ptr;

    // ---- JNI opaque 句柄类型（jni.h）----
    #[repr(C)]
    struct JniObj;
    type jobject = *mut JniObj;
    type jclass = jobject;
    type jstring = jobject;
    type jarray = jobject;
    type jfloatArray = jobject;
    type jobjectArray = jarray;
    type jint = i32;
    type jboolean = u8;
    type jsize = i32;
    type jfloat = f32;

    // JNIEnv_（C 形式）首字段是 const JNINativeInterface_ *functions；
    // 该表是一段定长函数指针数组，按固定槽位取用。
    #[repr(C)]
    struct JNIEnv {
        functions: *const *const c_void,
    }

    // 用到的槽位（0 基，含 reserved0..3 占 0..3）：
    //   GetObjectClass        = 31
    //   NewStringUTF          = 167
    //   GetStringUTFChars     = 169
    //   ReleaseStringUTFChars = 170
    //   GetArrayLength        = 171
    //   NewObjectArray        = 172
    //   GetObjectArrayElement = 173
    //   SetObjectArrayElement = 174
    //   NewFloatArray         = 181
    //   GetFloatArrayRegion   = 205
    //   SetFloatArrayRegion   = 213
    // 依据：openjdk/jdk master jni.h 的 JNINativeInterface_ 成员计数
    // （第 1 个函数成员 GetVersion 对应槽位 4），与 JNI 规范索引一致。
    const IDX_NEW_STRING_UTF: usize = 167;
    const IDX_GET_STRING_UTF_CHARS: usize = 169;
    const IDX_RELEASE_STRING_UTF_CHARS: usize = 170;
    const IDX_GET_ARRAY_LENGTH: usize = 171;
    const IDX_NEW_OBJECT_ARRAY: usize = 172;
    const IDX_GET_OBJECT_ARRAY_ELEMENT: usize = 173;
    const IDX_SET_OBJECT_ARRAY_ELEMENT: usize = 174;
    const IDX_NEW_FLOAT_ARRAY: usize = 181;
    const IDX_GET_FLOAT_ARRAY_REGION: usize = 205;
    const IDX_SET_FLOAT_ARRAY_REGION: usize = 213;
    const IDX_GET_OBJECT_CLASS: usize = 31;
    const TABLE_LEN: usize = 240; // 大于最后一个槽位 GetObjectRefType=232

    type GetStringUTFCharsFn =
        unsafe extern "C" fn(*mut JNIEnv, jstring, *mut jboolean) -> *const c_char;
    type ReleaseStringUTFCharsFn = unsafe extern "C" fn(*mut JNIEnv, jstring, *const c_char);
    type NewStringUTFFn = unsafe extern "C" fn(*mut JNIEnv, *const c_char) -> jstring;
    type GetArrayLengthFn = unsafe extern "C" fn(*mut JNIEnv, jarray) -> jsize;
    type GetFloatArrayRegionFn =
        unsafe extern "C" fn(*mut JNIEnv, jfloatArray, jsize, jsize, *mut jfloat);
    type SetFloatArrayRegionFn =
        unsafe extern "C" fn(*mut JNIEnv, jfloatArray, jsize, jsize, *const jfloat);
    type NewFloatArrayFn = unsafe extern "C" fn(*mut JNIEnv, jsize) -> jfloatArray;
    type NewObjectArrayFn =
        unsafe extern "C" fn(*mut JNIEnv, jsize, jclass, jobject) -> jobjectArray;
    type GetObjectArrayElementFn =
        unsafe extern "C" fn(*mut JNIEnv, jobjectArray, jsize) -> jobject;
    type SetObjectArrayElementFn = unsafe extern "C" fn(*mut JNIEnv, jobjectArray, jsize, jobject);
    type GetObjectClassFn = unsafe extern "C" fn(*mut JNIEnv, jobject) -> jclass;

    unsafe fn table(env: *mut JNIEnv) -> &'static [*const c_void] {
        std::slice::from_raw_parts((*env).functions, TABLE_LEN)
    }

    unsafe fn get_fn<F: Copy>(env: *mut JNIEnv, idx: usize) -> F {
        // E0512：F 是尺寸未定的泛型，transmute 拒绝；transmute_copy 按指针
        // 尺寸逐字节拷贝（所有 JNI 函数指针均为指针宽度）。
        std::mem::transmute_copy::<*const c_void, F>(&table(env)[idx])
    }

    /// JNI modified UTF-8 → 标准 UTF-8：
    /// - `0xC0 0x80` → U+0000；
    /// - `ED A0..AF 80..BF` + `ED B0..BF 80..BF`（6 字节代理对）→ 补充平面；
    /// 其余字节透传（modified UTF-8 对 BMP 非空字符与 UTF-8 相同）。
    fn cesu8_to_utf8(bytes: &[u8]) -> String {
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == 0xC0 && i + 1 < bytes.len() && bytes[i + 1] == 0x80 {
                out.push(0x00);
                i += 2;
            } else if b == 0xED
                && i + 5 < bytes.len()
                && (0xA0..=0xBF).contains(&bytes[i + 1])
                && (bytes[i + 2] & 0xC0) == 0x80
                && bytes[i + 3] == 0xED
                && (0xB0..=0xBF).contains(&bytes[i + 4])
                && (bytes[i + 5] & 0xC0) == 0x80
            {
                let hi: u32 =
                    0xD000 | (((bytes[i + 1] as u32 & 0x0F) << 6) | (bytes[i + 2] as u32 & 0x3F));
                let lo: u32 =
                    0xD000 | (((bytes[i + 4] as u32 & 0x0F) << 6) | (bytes[i + 5] as u32 & 0x3F));
                let cp = 0x10000u32 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                let c = char::from_u32(cp).unwrap_or('\u{FFFD}');
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                i += 6;
            } else {
                out.push(b);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// 标准 UTF-8 → JNI modified UTF-8（NewStringUTF 入参约定）：
    /// U+0000 → `0xC0 0x80`；补充平面 → 代理对（各 3 字节）；其余按 UTF-8。
    fn utf8_to_modified_utf8(s: &str) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::with_capacity(s.len() + 1);
        for c in s.chars() {
            let cp = c as u32;
            if cp > 0xFFFF {
                let v = cp - 0x10000;
                for unit in [0xD800 + (v >> 10), 0xDC00 + (v & 0x3FF)] {
                    out.push(0xE0 | ((unit >> 12) as u8));
                    out.push(0x80 | (((unit >> 6) & 0x3F) as u8));
                    out.push(0x80 | ((unit & 0x3F) as u8));
                }
            } else if cp == 0 {
                out.extend_from_slice(&[0xC0, 0x80]);
            } else if cp <= 0x7F {
                out.push(cp as u8);
            } else if cp <= 0x7FF {
                out.push(0xC0 | (cp >> 6) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            } else {
                out.push(0xE0 | (cp >> 12) as u8);
                out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
        }
        out.push(0);
        out
    }

    unsafe fn make_string(env: *mut JNIEnv, s: &str) -> jstring {
        let bytes = utf8_to_modified_utf8(s);
        let new_utf: NewStringUTFFn = get_fn(env, IDX_NEW_STRING_UTF);
        new_utf(env, bytes.as_ptr() as *const c_char)
    }

    unsafe fn string_from_jstring(env: *mut JNIEnv, s: jstring) -> Option<String> {
        if s.is_null() {
            return None;
        }
        let get: GetStringUTFCharsFn = get_fn(env, IDX_GET_STRING_UTF_CHARS);
        let release: ReleaseStringUTFCharsFn = get_fn(env, IDX_RELEASE_STRING_UTF_CHARS);
        let raw = get(env, s, ptr::null_mut());
        if raw.is_null() {
            return None;
        }
        let out = cesu8_to_utf8(CStr::from_ptr(raw).to_bytes());
        release(env, s, raw);
        Some(out)
    }

    /// 读出 `buf.len()` 个 float；arr 为 null 或长度不足返回 false。
    unsafe fn read_float_array(env: *mut JNIEnv, arr: jfloatArray, buf: &mut [f32]) -> bool {
        if env.is_null() || arr.is_null() {
            return false;
        }
        let len: GetArrayLengthFn = get_fn(env, IDX_GET_ARRAY_LENGTH);
        if len(env, arr) < buf.len() as jsize {
            return false;
        }
        let region: GetFloatArrayRegionFn = get_fn(env, IDX_GET_FLOAT_ARRAY_REGION);
        region(env, arr, 0, buf.len() as jsize, buf.as_mut_ptr());
        true
    }

    unsafe fn write_float_array(env: *mut JNIEnv, vals: &[f32]) -> jfloatArray {
        let new_arr: NewFloatArrayFn = get_fn(env, IDX_NEW_FLOAT_ARRAY);
        let arr = new_arr(env, vals.len() as jsize);
        if arr.is_null() {
            return ptr::null_mut();
        }
        let set: SetFloatArrayRegionFn = get_fn(env, IDX_SET_FLOAT_ARRAY_REGION);
        set(env, arr, 0, vals.len() as jsize, vals.as_ptr());
        arr
    }

    /// 生成 String[items.len()]（元素可为 null）；任意一步失败返回 null。
    unsafe fn make_string_array(env: *mut JNIEnv, items: &[Option<&str>]) -> jobjectArray {
        let probe = make_string(env, "");
        if probe.is_null() {
            return ptr::null_mut();
        }
        let get_class: GetObjectClassFn = get_fn(env, IDX_GET_OBJECT_CLASS);
        let cls = get_class(env, probe);
        let new_arr: NewObjectArrayFn = get_fn(env, IDX_NEW_OBJECT_ARRAY);
        let arr = new_arr(env, items.len() as jsize, cls, ptr::null_mut());
        if arr.is_null() {
            return ptr::null_mut();
        }
        let set: SetObjectArrayElementFn = get_fn(env, IDX_SET_OBJECT_ARRAY_ELEMENT);
        for (i, item) in items.iter().enumerate() {
            let elem = match item {
                Some(s) => make_string(env, s),
                None => ptr::null_mut(),
            };
            set(env, arr, i as jsize, elem);
        }
        arr
    }

    // ---- AudioNamesNative.codecKind ----
    // Java 声明：public static native String codecKind(String name);
    // 失败约定：name 为 null（或 env 为 null / Rust panic）→ 返回 NULL，
    // Java 侧得到 null（与 codec_kind 的 Option<&str> None 分支一致）。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioNamesNative_codecKind(
        env: *mut JNIEnv,
        _class: jclass,
        name: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe { codec_kind_impl(env, name) }))
            .unwrap_or(ptr::null_mut())
    }

    unsafe fn codec_kind_impl(env: *mut JNIEnv, name: jstring) -> jstring {
        if env.is_null() || name.is_null() {
            return ptr::null_mut();
        }
        let get: GetStringUTFCharsFn = get_fn(env, IDX_GET_STRING_UTF_CHARS);
        let release: ReleaseStringUTFCharsFn = get_fn(env, IDX_RELEASE_STRING_UTF_CHARS);
        let raw = get(env, name, ptr::null_mut());
        if raw.is_null() {
            return ptr::null_mut();
        }
        let s = cesu8_to_utf8(CStr::from_ptr(raw).to_bytes());
        release(env, name, raw);
        match dolby_app::audio_names::codec_kind(Some(&s)) {
            Some(out) => {
                debug_assert!(
                    out.is_ascii(),
                    "codec_kind 返回值含非 ASCII，需改走 modified-UTF8 编码"
                );
                let mut buf = out.as_bytes().to_vec();
                buf.push(0); // &str 不保证 NUL 终止，构造 C 字符串
                let new_utf: NewStringUTFFn = get_fn(env, IDX_NEW_STRING_UTF);
                new_utf(env, buf.as_ptr() as *const c_char)
            }
            None => ptr::null_mut(),
        }
    }

    // ---- QuatMathNative.angleBetween ----
    // Java 声明：public static native float angleBetween(float[] a, float[] b);
    // 失败约定：任一数组为 null、长度 < 4（或 env 为 null / Rust panic）→
    // 返回 Float.NaN（调用方以 NaN 判定输入非法，与四元数域无冲突）。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_headtrack_QuatMathNative_angleBetween(
        env: *mut JNIEnv,
        _class: jclass,
        a: jfloatArray,
        b: jfloatArray,
    ) -> jfloat {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            angle_between_impl(env, a, b)
        }))
        .unwrap_or(f32::NAN)
    }

    unsafe fn angle_between_impl(env: *mut JNIEnv, a: jfloatArray, b: jfloatArray) -> jfloat {
        if env.is_null() || a.is_null() || b.is_null() {
            return f32::NAN;
        }
        let len: GetArrayLengthFn = get_fn(env, IDX_GET_ARRAY_LENGTH);
        let region: GetFloatArrayRegionFn = get_fn(env, IDX_GET_FLOAT_ARRAY_REGION);
        if len(env, a) < 4 || len(env, b) < 4 {
            return f32::NAN;
        }
        let mut av = [0f32; 4];
        let mut bv = [0f32; 4];
        region(env, a, 0, 4, av.as_mut_ptr());
        region(env, b, 0, 4, bv.as_mut_ptr());
        dolby_app::quat_math::angle_between(&av, &bv)
    }

    // ---- QuatMathNative.conjugateTransform ----
    // Java 声明：public static native float[] conjugateTransform(float[] qCal, float[] qMeas);
    // 失败约定：任一数组 null 或长度 < 4（或 env null / panic）→ 返回 null。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_headtrack_QuatMathNative_conjugateTransform(
        env: *mut JNIEnv,
        _class: jclass,
        q_cal: jfloatArray,
        q_meas: jfloatArray,
    ) -> jfloatArray {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            conjugate_transform_impl(env, q_cal, q_meas)
        }))
        .unwrap_or(ptr::null_mut())
    }

    unsafe fn conjugate_transform_impl(
        env: *mut JNIEnv,
        q_cal: jfloatArray,
        q_meas: jfloatArray,
    ) -> jfloatArray {
        let mut qc = [0f32; 4];
        let mut qm = [0f32; 4];
        if !read_float_array(env, q_cal, &mut qc) || !read_float_array(env, q_meas, &mut qm) {
            return ptr::null_mut();
        }
        let mut out = [0f32; 4];
        dolby_app::quat_math::conjugate_transform(&qc, &qm, &mut out);
        write_float_array(env, &out)
    }

    // ---- QuatMathNative.slerp ----
    // Java 声明：public static native float[] slerp(float[] a, float[] b, float t);
    // 失败约定同 conjugateTransform。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_headtrack_QuatMathNative_slerp(
        env: *mut JNIEnv,
        _class: jclass,
        a: jfloatArray,
        b: jfloatArray,
        t: jfloat,
    ) -> jfloatArray {
        catch_unwind(AssertUnwindSafe(|| unsafe { slerp_impl(env, a, b, t) }))
            .unwrap_or(ptr::null_mut())
    }

    unsafe fn slerp_impl(
        env: *mut JNIEnv,
        a: jfloatArray,
        b: jfloatArray,
        t: jfloat,
    ) -> jfloatArray {
        let mut av = [0f32; 4];
        let mut bv = [0f32; 4];
        if !read_float_array(env, a, &mut av) || !read_float_array(env, b, &mut bv) {
            return ptr::null_mut();
        }
        let mut out = [0f32; 4];
        dolby_app::quat_math::slerp(&av, &bv, t, &mut out);
        write_float_array(env, &out)
    }

    // ---- AxisCalibrationNative.encode ----
    // Java 声明：public static native String encode(int error, float[] qCal, float orthoDeg, float residualDeg);
    // 构造 CalibrationResult::new(error, qCal, 0, ortho, residual, 0, 0, 0) 后调
    // axis_calibration::encode。qCal 为 null → encode(None) 语义（空串）；
    // qCal 长度 < 4 → 空串；env null → null；panic → null。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_headtrack_AxisCalibrationNative_encode(
        env: *mut JNIEnv,
        _class: jclass,
        error: jint,
        q_cal: jfloatArray,
        ortho_deg: jfloat,
        residual_deg: jfloat,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            axis_encode_impl(env, error, q_cal, ortho_deg, residual_deg)
        }))
        .unwrap_or(ptr::null_mut())
    }

    unsafe fn axis_encode_impl(
        env: *mut JNIEnv,
        error: jint,
        q_cal: jfloatArray,
        ortho_deg: jfloat,
        residual_deg: jfloat,
    ) -> jstring {
        if env.is_null() {
            return ptr::null_mut();
        }
        let r = if q_cal.is_null() {
            None
        } else {
            let mut q = [0f32; 4];
            if !read_float_array(env, q_cal, &mut q) {
                return make_string(env, "");
            }
            Some(dolby_app::axis_calibration::CalibrationResult::new(
                error,
                q,
                0.0,
                ortho_deg,
                residual_deg,
                0.0,
                0.0,
                0.0,
            ))
        };
        make_string(env, &dolby_app::axis_calibration::encode(r.as_ref()))
    }

    // ---- AxisCalibrationNative.decode ----
    // Java 声明：public static native float[] decode(String raw);
    // 成功 → [w,x,y,z,orthoDeg,residualDeg]；raw null / 解码失败 / env null /
    // panic → null。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_headtrack_AxisCalibrationNative_decode(
        env: *mut JNIEnv,
        _class: jclass,
        raw: jstring,
    ) -> jfloatArray {
        catch_unwind(AssertUnwindSafe(|| unsafe { axis_decode_impl(env, raw) }))
            .unwrap_or(ptr::null_mut())
    }

    unsafe fn axis_decode_impl(env: *mut JNIEnv, raw: jstring) -> jfloatArray {
        let Some(s) = string_from_jstring(env, raw) else {
            return ptr::null_mut();
        };
        let Some(r) = dolby_app::axis_calibration::decode(Some(&s)) else {
            return ptr::null_mut();
        };
        write_float_array(
            env,
            &[
                r.q_cal[0],
                r.q_cal[1],
                r.q_cal[2],
                r.q_cal[3],
                r.ortho_deg,
                r.residual_deg,
            ],
        )
    }

    // ---- AudioFormatNative.compat ----
    // Java 声明：public static native boolean compat(String a, String b);
    // null 透传为 None；env null / panic → false。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioFormatNative_compat(
        env: *mut JNIEnv,
        _class: jclass,
        a: jstring,
        b: jstring,
    ) -> jboolean {
        catch_unwind(AssertUnwindSafe(|| unsafe { compat_impl(env, a, b) })).unwrap_or(0)
    }

    unsafe fn compat_impl(env: *mut JNIEnv, a: jstring, b: jstring) -> jboolean {
        let sa = string_from_jstring(env, a);
        let sb = string_from_jstring(env, b);
        dolby_app::playback_format::compat(sa.as_deref(), sb.as_deref()) as u8
    }

    // ---- Ac4ProbeNative.probedCodec ----
    // Java 声明：public static native boolean probedCodec(String n);
    // Java 权威 null 语义（Ac4Probe.java:47）：n == null → return false（不抛 NPE）。
    // 非 null 走 dolby_app::ac4_probe::Ac4Probe::probed_codec(&str)（2H-7-7c golden
    // parity 已背书其与 toLowerCase(Locale.ROOT) 语义一致）。
    // env null / panic → false。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_Ac4ProbeNative_probedCodec(
        env: *mut JNIEnv,
        _class: jclass,
        n: jstring,
    ) -> jboolean {
        catch_unwind(AssertUnwindSafe(|| unsafe { probed_codec_impl(env, n) })).unwrap_or(0)
    }

    unsafe fn probed_codec_impl(env: *mut JNIEnv, n: jstring) -> jboolean {
        let s = if n.is_null() {
            None
        } else {
            string_from_jstring(env, n)
        };
        match s {
            Some(s) => dolby_app::ac4_probe::Ac4Probe::probed_codec(&s) as u8,
            None => 0,
        }
    }

    // ---- AudioFormatNative.resolve ----
    // Java 声明：public static native String[] resolve(int format, String[] names);
    // 按实际签名 resolve(format, names, local, extracted) 调用，local/extracted
    // 暂传 None（Source 载体接口随 2H-7-10c 切换需要再加）。返回 String[3] =
    // {kind, decoder, inferred:"1"/"0"}，元素可为 null；names 为 null → None；
    // names 含 null 元素 → 按空串处理；env null / panic → null。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioFormatNative_resolve(
        env: *mut JNIEnv,
        _class: jclass,
        format: jint,
        names: jobjectArray,
    ) -> jobjectArray {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            resolve_impl(env, format, names)
        }))
        .unwrap_or(ptr::null_mut())
    }

    unsafe fn resolve_impl(env: *mut JNIEnv, format: jint, names: jobjectArray) -> jobjectArray {
        if env.is_null() {
            return ptr::null_mut();
        }
        let names_v: Option<Vec<String>> = if names.is_null() {
            None
        } else {
            let len: GetArrayLengthFn = get_fn(env, IDX_GET_ARRAY_LENGTH);
            let get_elem: GetObjectArrayElementFn = get_fn(env, IDX_GET_OBJECT_ARRAY_ELEMENT);
            let n = len(env, names);
            let mut v = Vec::with_capacity(n as usize);
            for i in 0..n {
                let elem = get_elem(env, names, i);
                v.push(string_from_jstring(env, elem).unwrap_or_default());
            }
            Some(v)
        };
        let pf = dolby_app::playback_format::resolve(format, names_v.as_deref(), None, None);
        make_string_array(
            env,
            &[
                pf.kind.as_deref(),
                pf.decoder.as_deref(),
                Some(if pf.inferred { "1" } else { "0" }),
            ],
        )
    }

    // ---- AudioFormatNative.resolveFull ----
    // Java 声明：public static native String[] resolveFull(int format, String[] names,
    //   String localEnc, String extractedEnc);
    // local/extracted 以 D' 编码串传入（playback_format::decode_source，"-" = null）。
    // 返回 String[4] = {hex(kind)|"-", hex(decoder)|"-", sourceEnc|"-", "true"/"false"}；
    // names 为 null → None；names 含 null 元素 → 按空串处理；env null / panic → null 数组。
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioFormatNative_resolveFull(
        env: *mut JNIEnv,
        _class: jclass,
        format: jint,
        names: jobjectArray,
        local_enc: jstring,
        extracted_enc: jstring,
    ) -> jobjectArray {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            resolve_full_impl(env, format, names, local_enc, extracted_enc)
        }))
        .unwrap_or(ptr::null_mut())
    }

    unsafe fn resolve_full_impl(
        env: *mut JNIEnv,
        format: jint,
        names: jobjectArray,
        local_enc: jstring,
        extracted_enc: jstring,
    ) -> jobjectArray {
        if env.is_null() {
            return ptr::null_mut();
        }
        let names_v: Option<Vec<String>> = if names.is_null() {
            None
        } else {
            let len: GetArrayLengthFn = get_fn(env, IDX_GET_ARRAY_LENGTH);
            let get_elem: GetObjectArrayElementFn = get_fn(env, IDX_GET_OBJECT_ARRAY_ELEMENT);
            let n = len(env, names);
            let mut v = Vec::with_capacity(n as usize);
            for i in 0..n {
                let elem = get_elem(env, names, i);
                v.push(string_from_jstring(env, elem).unwrap_or_default());
            }
            Some(v)
        };
        let local = string_from_jstring(env, local_enc)
            .and_then(|s| dolby_app::playback_format::decode_source(&s));
        let extracted = string_from_jstring(env, extracted_enc)
            .and_then(|s| dolby_app::playback_format::decode_source(&s));
        let pf = dolby_app::playback_format::resolve(format, names_v.as_deref(), local, extracted);
        make_string_array(
            env,
            &[
                Some(dolby_app::playback_format::hex_or_dash(pf.kind.as_deref())).as_deref(),
                Some(dolby_app::playback_format::hex_or_dash(
                    pf.decoder.as_deref(),
                ))
                .as_deref(),
                Some(dolby_app::playback_format::encode_source(
                    pf.source.as_ref(),
                ))
                .as_deref(),
                Some(if pf.inferred { "true" } else { "false" }).as_deref(),
            ],
        )
    }

    // ---- AudioDumpNative (2H-7-11-4a) ----
    // All wire strings are raw D′ plaintext; only values whose semantics are
    // free-form (dump/player text) come straight from Java.
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_parse(
        env: *mut JNIEnv,
        _class: jclass,
        dump: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(text) = string_from_jstring(env, dump) else {
                return ptr::null_mut();
            };
            let list = dolby_app::audio_dump::parse(&text);
            make_string(env, &dolby_app::playing_codec::encode_playings(&list))
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_key(
        env: *mut JNIEnv,
        _class: jclass,
        playing_wire: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(wire) = string_from_jstring(env, playing_wire) else {
                return ptr::null_mut();
            };
            let Some(p) = dolby_app::playing_codec::decode_playing(&wire) else {
                return ptr::null_mut();
            };
            make_string(env, &dolby_app::audio_dump::key(&p))
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_main(
        env: *mut JNIEnv,
        _class: jclass,
        playings_wire: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(wire) = string_from_jstring(env, playings_wire) else {
                return ptr::null_mut();
            };
            let Some(list) = dolby_app::playing_codec::decode_playings(&wire) else {
                return ptr::null_mut();
            };
            let out = match dolby_app::audio_dump::main(&list) {
                Some(p) => dolby_app::playing_codec::encode_playing(p),
                None => "-".to_string(),
            };
            make_string(env, &out)
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_parseMain(
        env: *mut JNIEnv,
        _class: jclass,
        dump: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(text) = string_from_jstring(env, dump) else {
                return ptr::null_mut();
            };
            let out = match dolby_app::playing_codec::parse_main(&text) {
                Some(p) => dolby_app::playing_codec::encode_playing(&p),
                None => "-".to_string(),
            };
            make_string(env, &out)
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_playerExclusive(
        env: *mut JNIEnv,
        _class: jclass,
        text: jstring,
        pid: jint,
    ) -> jboolean {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return 0;
            }
            // A null Java string is a valid Java-domain input (returns false),
            // unlike a failed GetStringUTFChars allocation, which is also false.
            let s = string_from_jstring(env, text);
            if !text.is_null() && s.is_none() {
                return 0;
            }
            dolby_app::audio_dump::player_exclusive(s.as_deref(), pid) as u8
        }))
        .unwrap_or(0)
    }

    // ---- AudioDumpNative 4b: CC1 / EX1 objects ----
    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_codecClients(
        env: *mut JNIEnv,
        _class: jclass,
        dump: jstring,
        pid: jint,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(text) = string_from_jstring(env, dump) else {
                return ptr::null_mut();
            };
            let c = dolby_app::audio_dump::codec_clients(&text, pid);
            make_string(env, &dolby_app::object_codec::encode_codec_clients(&c))
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_extractors(
        env: *mut JNIEnv,
        _class: jclass,
        dump: jstring,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(text) = string_from_jstring(env, dump) else {
                return ptr::null_mut();
            };
            let e = dolby_app::audio_dump::extractors(&text);
            make_string(env, &dolby_app::object_codec::encode_extractors(&e))
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_uniqueExtractor(
        env: *mut JNIEnv,
        _class: jclass,
        extractors_wire: jstring,
        owner: jint,
    ) -> jstring {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return ptr::null_mut();
            }
            let Some(wire) = string_from_jstring(env, extractors_wire) else {
                return ptr::null_mut();
            };
            let Some(e) = dolby_app::object_codec::decode_extractors(&wire) else {
                return ptr::null_mut();
            };
            let out = match dolby_app::audio_dump::unique_extractor(&e, owner) {
                Some(src) => dolby_app::playback_format::encode_source(Some(&src)),
                None => "-".to_string(),
            };
            make_string(env, &out)
        }))
        .unwrap_or(ptr::null_mut())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn Java_org_lunaris_dolby_info_AudioDumpNative_systemHasActive(
        env: *mut JNIEnv,
        _class: jclass,
        extractors_wire: jstring,
    ) -> jboolean {
        catch_unwind(AssertUnwindSafe(|| unsafe {
            if env.is_null() {
                return 0;
            }
            let Some(wire) = string_from_jstring(env, extractors_wire) else {
                return 0;
            };
            let Some(e) = dolby_app::object_codec::decode_extractors(&wire) else {
                return 0;
            };
            dolby_app::audio_dump::system_has_active(&e) as u8
        }))
        .unwrap_or(0)
    }
}
