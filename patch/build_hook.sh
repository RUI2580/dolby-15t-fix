#!/bin/bash
# 编译补丁代码：hook.c、hook_dms.c、hook_ac4.c、hook_gdp.c、nuplayer.S -> out/*.bin
set -e
cd "$(dirname "$0")"
if [ -n "$NDK_BIN" ]; then
  B="$NDK_BIN"
elif [ -n "$ANDROID_NDK_HOME" ]; then
  B=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin | awk '{print $1}')
elif [ -n "$ANDROID_NDK_ROOT" ]; then
  B=$(echo "$ANDROID_NDK_ROOT"/toolchains/llvm/prebuilt/*/bin | awk '{print $1}')
else
  B=/f/sdk/android/ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin
fi
EXE=; [ -x "$B/clang.exe" ] && EXE=.exe
mkdir -p out
for h in hook hook_dms hook_ac4 hook_gdp; do
  X=; [ $h != hook ] && X=-mgeneral-regs-only   # 只用普通指令，便于核对
  OPT=-O2; [ $h = hook_ac4 ] && OPT=-Oz
  "$B/clang$EXE" --target=aarch64-linux-android30 $OPT -fPIC -ffreestanding -fno-builtin -fno-stack-protector \
    -fno-jump-tables -mbranch-protection=none -mno-outline-atomics -fno-asynchronous-unwind-tables -fno-unwind-tables \
    -ffunction-sections -Wall -Wextra -Werror $X -c $h.c -o out/$h.o
  "$B/ld.lld$EXE" -T $h.ld -nostdlib -static --no-dynamic-linker out/$h.o -o out/$h.elf
  "$B/llvm-objcopy$EXE" -O binary --only-section=.text out/$h.elf out/$h.bin
  echo "$h 剩余重定位：$("$B/llvm-readelf$EXE" -r out/$h.elf | grep -c R_AARCH64 || true)"
  "$B/llvm-readelf$EXE" -SW out/$h.elf | grep -E '\.(text|data|bss|rodata|got)' || true
  sha256sum out/$h.bin; stat -c '%s 字节' out/$h.bin
done
"$B/clang$EXE" --target=aarch64-linux-android30 -c nuplayer.S -o out/nuplayer.o
"$B/ld.lld$EXE" -T nuplayer.ld -nostdlib -static --no-dynamic-linker out/nuplayer.o -o out/nuplayer.elf
"$B/llvm-objcopy$EXE" -O binary --only-section=.text out/nuplayer.elf out/nuplayer.bin
sha256sum out/nuplayer.bin; stat -c '%s 字节' out/nuplayer.bin
