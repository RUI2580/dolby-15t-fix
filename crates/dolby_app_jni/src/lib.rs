//! dolby_app_jni — 手写 JNI 胶水层（零依赖）。
//!
//! 暴露 2 个 dolby_app 纯函数给 LunarisDolby APK（2H-7-10a 最小闭环）：
//! - `Java_org_lunaris_dolby_info_AudioNamesNative_codecKind`
//! - `Java_org_lunaris_dolby_headtrack_QuatMathNative_angleBetween`
//!
//! JNI 函数表槽位采用手写偏移：JNI 规范固定 `JNINativeInterface_` 布局
//! （ART 与 HotSpot 一致，ABI 稳定），本文槽位已对 openjdk/jdk master 的
//! `src/java.base/share/native/include/jni.h` 结构逐项程序化计数核验，
//! 并与《JNI Functions》索引表逐一吻合（含 reserved0..3 的 0..3 偏移）。
//! 每个入口均套 `catch_unwind`，Rust panic 不会穿过 `extern "C"` 边界。
//! 非 Android target 下本 crate 为空 lib（cargo test --workspace 不受影响）。

#![deny(unsafe_code)]

#[cfg(target_os = "android")]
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
    //   NewStringUTF          = 167
    //   GetStringUTFChars     = 169
    //   ReleaseStringUTFChars = 170
    //   GetArrayLength        = 171
    //   GetFloatArrayRegion   = 205
    // 依据：openjdk/jdk master jni.h 的 JNINativeInterface_ 成员计数
    // （第 1 个函数成员 GetVersion 对应槽位 4），与 JNI 规范索引一致。
    const IDX_NEW_STRING_UTF: usize = 167;
    const IDX_GET_STRING_UTF_CHARS: usize = 169;
    const IDX_RELEASE_STRING_UTF_CHARS: usize = 170;
    const IDX_GET_ARRAY_LENGTH: usize = 171;
    const IDX_GET_FLOAT_ARRAY_REGION: usize = 205;
    const TABLE_LEN: usize = 240; // 大于最后一个槽位 GetObjectRefType=232

    type GetStringUTFCharsFn =
        unsafe extern "C" fn(*mut JNIEnv, jstring, *mut jboolean) -> *const c_char;
    type ReleaseStringUTFCharsFn = unsafe extern "C" fn(*mut JNIEnv, jstring, *const c_char);
    type NewStringUTFFn = unsafe extern "C" fn(*mut JNIEnv, *const c_char) -> jstring;
    type GetArrayLengthFn = unsafe extern "C" fn(*mut JNIEnv, jarray) -> jsize;
    type GetFloatArrayRegionFn =
        unsafe extern "C" fn(*mut JNIEnv, jfloatArray, jsize, jsize, *mut jfloat);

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
}
