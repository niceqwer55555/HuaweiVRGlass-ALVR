# deps/ — 编译依赖（必须纳入 git 让源码包自包含）

本目录下的依赖被根 `.gitignore`（`deps` 一行）默认忽略，但它们是**从源码重编本项目的依赖**。
CI 的 `package-source` job 用 `git archive HEAD` 打包源码，**只包含 git 跟踪文件**；因此这些
编译必需的目录必须通过 `git add -f` 强制纳入版本管理，否则源码包交付后别人无法重编。

## 目录说明

| 目录 | 用途 | 性质 | 引用位置 | 是否入库 |
|---|---|---|---|---|
| `android_openxr/armeabi-v7a/` | 华为私有 OpenXR loader（`libxr_loader.so` / `libopenxr_loader.so`），SHA `7d2cd6d4…e1b337`，与原版 APK 内 loader 逐字节一致 | **真实华为二进制** | `build_native.sh` 的 `-L native`、`client_openxr/Cargo.toml` 的 `runtime_libs` | ✅ force-add |
| `openxrs-huawei/` | `openxr` 0.18.0 + `openxr-sys` 0.10.0，官方 crates.io 源码 + 注入空特性 `huawei-loader-linked`/`huawei-openxr-1-0-3` 与 API 版本 1.0.3 补丁 | **占位 crate**（真实华为 fork 已丢失） | `alvr/client_openxr/Cargo.toml`：`openxr = { path = "../../deps/openxrs-huawei/openxr", features = [...] }`；根 `Cargo.toml` 将其 `exclude` 出 workspace 单独构建 | ✅ force-add |
| `wgpu-hal-huawei/` | `wgpu-hal` 24.0.0，官方 crates.io 源码 + 注入空特性 `huawei-vr-egl` | **占位 crate**（真实华为 fork 已丢失） | 根 `Cargo.toml`：`wgpu-hal = { path = "deps/wgpu-hal-huawei" }` | ✅ force-add |
| `huawei-driver/`、`huawei-desktop/`、`huawei-usb-driver/` | 华为官方 PC VR 驱动的完整备份 | 真实华为资源 | 运行时资源 | ✅ 已跟踪 |
| `linux/` | Ubuntu 系统 FFmpeg 的 pkgconfig 产物（`prefix=/usr`），可由系统 pkg-config 再生，无代码引用 | 可再生构建产物 | 无 | ❌ 不入库 |

## 占位 crate 的重要说明

`openxrs-huawei/` 与 `wgpu-hal-huawei/` 由 `scripts/huawei/prepare_placeholder_crates.py` 生成：
从 crates.io 下载官方版，注入空的华为特性（让 cargo 依赖解析/编译通过），并给 openxr 打上
"API 版本固定为 1.0.3"补丁。**它们与真实华为 fork 不等价**：真实华为渲染链路已丢失，占位版
只保证"能编译"。CI 构建时会再次运行该脚本重建这两个目录（产出等价内容）。

把它们纳入 git 的目的，是让 `git archive` 源码包**离线自包含**——拿到源码包的人无需联网跑
重建脚本也能直接编译服务端。**注意：用占位 crate 编出的客户端不可用；交付客户端必须使用
原作者二进制 APK（`assets/HuaweiVRGlass-armv7.apk`），不要尝试自编译客户端。**

## 维护约定

- 新增/更新 `android_openxr`、`openxrs-huawei`、`wgpu-hal-huawei` 下的文件后，务必 `git add -f`
  强制暂存，并确认 `git ls-files deps/<目录> | wc -l` 与工作区文件数一致。
- 版本需与 `Cargo.lock` 对齐：`wgpu-hal 24.0.0`、`openxr 0.18.0`、`openxr-sys 0.10.0`。
- `libvrsdk.so` 是华为设备端系统库（由 `com.huawei.hvrsdkserverapp` 运行时提供），不在
  APK/SDK 内，无需补齐。
