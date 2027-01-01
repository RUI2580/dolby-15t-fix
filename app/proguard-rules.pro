# R8 / ProGuard keep rules for JNI bridge classes (pre-staged for when shrinker is enabled).
# Note: build_app.py currently invokes D8 directly without --pg-conf (shrinker disabled),
# so these rules are verified by CI (tools/artifact_guard.py r8-keep-check) and applied
# unchanged whenever R8/ProGuard shrinking is enabled in the future.

keep class org.lunaris.dolby.info.AudioNamesNative { *; }
keep class org.lunaris.dolby.info.AudioFormatNative { *; }
keep class org.lunaris.dolby.info.AudioDumpNative { *; }
keep class org.lunaris.dolby.info.Ac4ProbeNative { *; }
keep class org.lunaris.dolby.headtrack.QuatMathNative { *; }
keep class org.lunaris.dolby.headtrack.AxisCalibrationNative { *; }
