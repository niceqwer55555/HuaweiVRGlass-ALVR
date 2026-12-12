#!/usr/bin/env bash
# 编译客户端② ARMv7 原生库；可单独重跑。
set -euo pipefail
CLIENT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(cd "$CLIENT_DIR/../.." && pwd)"
SRC="$ROOT"
cd "$SRC"

NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [ -z "$NDK" ]; then
  for p in /home/user/ndk/android-ndk-r25c /opt/android-ndk-r25c /opt/android-ndk; do
    [ -d "$p" ] && NDK="$p" && break
  done
fi
[ -n "$NDK" ] || { echo "缺 Android NDK r25c：设置 ANDROID_NDK_HOME"; exit 1; }
TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64"
[ -d "$TC" ] || TC="$NDK/toolchains/llvm/prebuilt/windows-x86_64"
CC="$TC/bin/armv7a-linux-androideabi26-clang"
CXX="$TC/bin/armv7a-linux-androideabi26-clang++"
AR="$TC/bin/llvm-ar"
[ -x "$CC" ] || CC="$TC/bin/armv7a-linux-androideabi24-clang"
[ -x "$CXX" ] || CXX="$TC/bin/armv7a-linux-androideabi24-clang++"

LOADER_DIR="$SRC/deps/android_openxr/armeabi-v7a"
mkdir -p "$LOADER_DIR"

# 华为私有 OpenXR loader 是链接期(rustc -L native=)与运行时(runtime_libs)的硬依赖。
# 该 deps 目录已 git add -f 纳入源码包，正常重编直接复用；仅当源码包缺此目录时，
# 才回退从 sdk/ 里的华为私有 SDK 复制。两条路径产出同一个 so(SHA 7d2cd6d4…e1b337)。
SDK_LOADER="$ROOT/sdk/hvrsdk-openxr-3.5.0.79/sdkDemo/HVRSDK_XrDemo/jni/armeabi-v7a/libxr_loader.so"
EXPECTED_SHA="7d2cd6d4a4f2c674cc96c53f35625de0ab7d11171046b18e0dbaf87496e1b337"
sha_of() { sha256sum "$1" 2>/dev/null | awk '{print $1}'; }

if [ "$(sha_of "$LOADER_DIR/libxr_loader.so")" != "$EXPECTED_SHA" ]; then
  [ -f "$SDK_LOADER" ] || { echo "缺华为 OpenXR loader：deps/android_openxr 与 sdk/ 均无 libxr_loader.so"; exit 1; }
  echo "deps/android_openxr 缺 loader，从 sdk/ 补齐"
  cp "$SDK_LOADER" "$LOADER_DIR/libxr_loader.so"
fi
# libopenxr_loader.so 仅文件名不同(链接期别名)，内容与 libxr_loader.so 完全一致。
if [ "$(sha_of "$LOADER_DIR/libopenxr_loader.so")" != "$EXPECTED_SHA" ]; then
  cp "$LOADER_DIR/libxr_loader.so" "$LOADER_DIR/libopenxr_loader.so"
fi
[ "$(sha_of "$LOADER_DIR/libxr_loader.so")" = "$EXPECTED_SHA" ] || { echo "loader 校验失败"; exit 1; }
echo "华为 OpenXR loader 就绪: $LOADER_DIR"

export CC="$CC" CXX="$CXX" AR="$AR"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$CC"
export RUSTFLAGS="-L native=$LOADER_DIR"
env "CC_armv7-linux-androideabi=$CC" "CXX_armv7-linux-androideabi=$CXX" "AR_armv7-linux-androideabi=$AR" \
  cargo build -p alvr_client_openxr --target armv7-linux-androideabi --release

# 不做 strip 裁剪：保留完整 so（含首帧重试等逻辑的符号与调试信息）。
# 之前 llvm-strip --strip-unneeded 是为减小体积，裁剪后的 APK 实测进 VR 不可用，已停用。

# 不再构建 arm64-v8a：可用原版 APK 只有 armeabi-v7a，arm64 手机会自动回落到 32 位库。
# 本地重编的 aarch64 客户端未被华为运行时验证，打入 APK 后会被优先加载并导致进 VR 闪退；
# 需要恢复时请直接换回作者发布的原版 .so，而不是重新编译一份。
