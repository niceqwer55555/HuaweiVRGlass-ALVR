# Android OpenXR loader（华为私有）

本目录补齐的是**客户端从源码重编所需的华为私有 OpenXR loader**，是编译链的硬依赖：

- `armeabi-v7a/libxr_loader.so`：OpenXR loader 本体。其内嵌 manifest 把华为设备上的
  `libvrsdk.so`（由系统服务 `com.huawei.hvrsdkserverapp` 提供）指定为 OpenXR runtime。
- `armeabi-v7a/libopenxr_loader.so`：仅文件名不同（链接期别名），内容与 `libxr_loader.so`
  完全一致。

## 来源与一致性

- 来源：华为 `hvrsdk-openxr-3.5.0.79/sdkDemo/HVRSDK_XrDemo/jni/armeabi-v7a/libxr_loader.so`。
- SHA256：`7d2cd6d4a4f2c674cc96c53f35625de0ab7d11171046b18e0dbaf87496e1b337`。
- 该 SHA 与原作者发布的可用 APK（`assets/HuaweiVRGlass-armv7.apk`）内的 `libxr_loader.so`
  **逐字节一致**，因此本目录的 loader 与已验证可用客户端等价。

## 用途

- `alvr/client_openxr/Cargo.toml` 的 `runtime_libs = "../../deps/android_openxr"` 会打包本目录。
- `alvr/client_openxr/scripts/build_native.sh` 用 `-L native=deps/android_openxr/armeabi-v7a`
  做链接期查找；脚本会校验此目录的 loader，缺失时才回退从 `sdk/` 复制。

本目录通过 `git add -f` 纳入版本管理（`.gitignore` 默认忽略整个 `deps/`），确保 `git archive`
打出的源码包自包含，拿到源码即可重编客户端，无需另附华为私有 SDK。
