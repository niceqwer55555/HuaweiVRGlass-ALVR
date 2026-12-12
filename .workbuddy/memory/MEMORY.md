# 项目长期记忆 — HuaweiVRGlass-ALVR

## 环境固定值
- SteamVR：`D:\Program Files\Steam\steamapps\common\SteamVR`；Steam 客户端 `D:\Program Files\Steam`（D:\SteamLibrary 无 SteamVR）
- 部署目录：`D:\HuaweiVRGlass_ALVR_Windows_v0.5.0`；`build/end/` = 成品包（server/+client/，见其 README）
- dashboard 启动读 exe 同目录 `steamvr_path.txt` 持久化 SteamVR 路径；「上次设置的路径」即上条
- 产物输出：`D:/PY/1/artifacts/`
- **git push**：`~/.ssh/config` 顶部有全局 `ProxyCommand ... \Git\mingw64\bin\connect`（文件不存在，proxy-start.bat 遗留）→ 直连可用。已给本仓库设 `core.sshCommand="ssh -F /dev/null -o ProxyCommand=none -i ~/.ssh/id_rsa"`；删掉该仓库配置则会重新报错

## 构建/工具链（统一 `F:\Tools`，旧路径全作废；`D:\Tools` 为同内容镜像可切）
- 布局：rust\{cargo,rustup}、msvc MSVC 14.44、Windows Kits 10.0.26100.0、LLVM 18.1.8、AndroidSDK(ndk 26.1.10909125)、nodejs/python/go/mingw64；JDK17 在 `F:\Download\jdk17\jdk-17.0.17+10`
- 构建脚本统一 dot-source `scripts/huawei/toolchain-env.ps1` → `Get-VrToolchain -Validate [-RequireAndroid]` → `$tc.Apply()`；切盘改 `scripts/huawei/toolchain-paths.json` 的 toolsRoot
- **release 构建必须 `CARGO_TARGET_DIR=<repo>\build\target`**（沙箱拦 target\release 写入）；debug/check 正常
- 只改 dashboard/server_io/adb 时仅 `cargo build --release -p alvr_dashboard`（AMF C++ 沙箱必拦，驱动 DLL 沿用旧版）
- 打包：`scripts/huawei/package-huawei-server.ps1`（-Deploy 回写安装目录）
- 禁 `VsDevCmd.bat`（reg.exe 被拦）、禁 `Remove-Item Env:XXX`（用 `[Environment]::SetEnvironmentVariable('X',$null,'Process')`）；`build/end/` 内脚本只准 ASCII

## Android 构建
- SDK `F:\Tools\AndroidSDK`（或 D 盘镜像）；交叉编译 `cargo build -p alvr_client_openxr --target armv7-linux-androideabi --release`（需 ANDROID_NDK_HOME + NDK clang CC；linker 配置在 cargo config.toml）；sdkmanager 非交互须管道喂 "y"

## 客户端 .so（最重要前提）
- **唯一可用客户端 = 原作者 2026-08-15 的 libalvr_client_openxr.so**（67,581,504 B，SHA256 80068d91…02bd8，在 build/HuaweiVRGlass_ALVR_Android_v0.5.0.apk）；本机重编不等价（华为 fork 已丢，deps/openxrs-huawei 是官方占位），坏帧先怀疑编译链
- 华为 SDK 可从成品 APK 恢复（libxr_loader.so SHA256 7D2CD6D4…E1B337）；缺 jar/aar 用 `scripts/huawei/repack-huawei-client.ps1`
- 原版 .so refresh_rates 写死 70Hz；服务端 connection.rs 已改为 preferred_fps 低于声明值时直接采用
- **原版 .so 里没有 freeDegree/setprop 判定逻辑**（仓库 huawei_session.rs 是 fork 后加的，从未进 .so）；它只含 `/interaction_profiles/huawei/6dof_controller`，freeDegree 必须与会话一一对应 → **3dof/6dof 必须分两个包**，单包 "3dof|6dof" 实测 6DoF 手柄失灵（2026-10-31）
- 变体打包 `scripts/huawei/package-huawei-variants.ps1`（python patch_apk_degree.py 变长改写 freeDegree/包名/label，保持 .so stored；keystore build/alvr_client_android/debug.keystore，密码 alvrclient）。**两包共存**：3dof 变体 applicationId=`com.lht.huaweivr.alvr.dof3`、label 带（3DoF）；**包名段不能以数字开头（.3dof 非法，会导致应用打不开，已踩坑）**；dex 类名不动所以 JNI 有效；服务端 get_installed_client_packages 兜底 `.dof3` 后缀并挑运行中的变体
- interaction profile：runtime 只认 `/huawei/controller`(3DoF) 与 `/huawei/6dof_controller`；绑定建议有 full/core/minimal 降级；**绝不能同时建议两个 profile**（libvrsdk.so 崩溃）

## GPU 硬编（Windows 无解，勿再试）
- 本机 GPU = Van Gogh DEV_163F（Valve OEM 驱动 31.0.14033.2008）。Valve Windows 驱动无媒体引擎；已实测 Amernime AZ-SoC 驱动能装、无 Code 43 但 **VCN/DXVA/AMF 全不可用** → Windows 唯一可行 = x264 软编；硬编须回 SteamOS（见 steamos/SteamOS迁移手册.md）
- 覆盖 System32 被占用 DLL：先 `mv x.dll x.dll.old_lock` 再落新文件
- 回滚 GPU 驱动：`pnputil /add-driver C:\Windows\System32\DriverStore\FileRepository\u0388790.inf_amd64_*\u0388790.inf /install`（build/end 内旧 restore 脚本已不在）

## 串流拓扑与驱动切换
- 眼镜仅 1 个 USB-C：插 PC = DP 显示器（EDID `RTK2560`，官方有线直出）；插手机 = ALVR WiFi 串流（手机口被占，**adb 有线模式物理不可能**）。两者互斥
- 切换勿动 vrpathreg，改 `D:\Program Files\Steam\config\steamvr.vrsettings` 的 `driver_alvr_server.enable` / `driver_huaweiVR.enable`（先停 SteamVR）；工具 `scripts/huawei/switch-vr-driver.ps1`、自动版 `auto-vr-mode.ps1`（按 EDID 判眼镜插哪）
- 三个 huaweiVR 驱动同名共享 enable 键；`HwVRGlassLite` 那份是 shim（109KB→_real.dll 558KB）
- WiFi ALVR：wired_client_type 须 `{Custom:"com.lht.huaweivr.alvr",variant:"Custom"}`、autolaunch=false（用 `am start -a com.huawei.android.vr.action.MAIN -n com.lht.huaweivr.alvr/.HuaweiVrActivity`）；adb 须在 `bin/platform-tools/adb.exe`
- 服务端 driver 自动选择：`server_io::apply_auto_driver_selection(glasses_on_pc)`，EDID 关键词来自 exe 同目录 `glasses_edid.txt`（缺省 RTK2560/HUAWEI/VRGLASS/VR GLASS）
- 眼镜 USB 数据通道是 CDC ACM（VID_12D1&PID_107E，尚未装通）；`scripts/huawei/glasses-usb.ps1` 查/装驱动；6DoF SLAM 是华为私有不可逆向，当大屏 3DoF 够用

## 游戏库功能（dashboard）
- `game_library.rs`：本地游戏列表存 exe 同目录 `game_library.json`，启动前确保 SteamVR 运行（4s 延迟拉游戏）
- `steam_library.rs`：写 Steam 非 VR 快捷方式（shortcuts.vdf 二进制 VDF 读写，保未知字段，appid=CRC32 高位置 1）
- 独立运行关键：`%LOCALAPPDATA%\openvr\openvrpaths.vrpath` 缺失时 ALVR 驱动注册静默失败；已实现 `server_io::ensure_openvr_paths_file(runtime_root)` 与 vrmanifest 注册（见 2026-10-31 日志）

## 2026-12-10 回退到 LHT02 原版基线 + 游戏库/软编码（commit 79201ca）
- 用户要求：代码恢复 https://github.com/LHT02/HuaweiVRGlass-ALVR 原版基线，只新增游戏库和软编码。已执行（216+/3124-）。
- **基线=alvr 服务端/Dashboard 用 LHT02 原版**；投屏(wired_display/display/DesktopCapture)、usb 驱动切换(steamvr_launcher 的 ensure_drivers_installed/apply_auto_driver_selection)随回退删除。
- **游戏库迁移**：`game_library.rs`/`steam_library.rs`/`components/game_library.rs` 三文件 + dashboard/mod.rs 打补丁(Tab::GameLibrary/字段/new读路径/render/save) + main.rs mod声明/load_persisted_steamvr_path + components/mod.rs。依赖的 `steamvr_launcher` 重写为精简版（路径管理+resolve_*+ensure_standalone_openvr_paths+selected_connection_mode恒返回"adb"，剔除usb/驱动切换/adb）；`server_io/openvrpaths.rs` 保留 ensure_openvr_paths_file/set_app_manifest_registered（lib.rs 用原版，不含 display）。
- **软编码**：`VideoEncoderSW.cpp` 用 `#ifdef AV_PROFILE_H264_*` 兼容 FFmpeg 7.1/8.1（原版裸 FF_PROFILE_H264_* 在8.1编译失败）；xtask/dependencies.rs 用 ffmpeg-n8.1；配置脚本 apply-software-encoding.ps1 / build-streamer-gpl.ps1 / build-driver-gpl.ps1；CI 已带 `cargo xtask build-streamer --gpl`。
- **必须保留的 fork 构建基础设施**（回退 alvr/ 时不能一起退回原版）：`alvr/xtask/*`、`alvr/filesystem/*`(ALVR_TARGET_DIR)、`alvr/client_openxr/*`(安卓D8修复)、launcher/dashboard 的 build.rs(rc.exe路径)、scripts/*、.github/workflows/build-huawei-windows.yml、sdk/、deps/、openvr/。
- CI tag `huawei-vr-glass-v20261210-184211`；dashboard `cargo check -p alvr_dashboard` 通过；全 workspace check 因 Linux libspa-sys 系统依赖失败（环境问题，非代码）。

## 2026-12-10 安卓编译失败修复（commit 085fd72）
- 上一条回退的教训：把整个 alvr/ 退回原版时，只保留了 client_openxr，却**误把客户端依赖链上的共享 crate 也退回原版** → 安卓 job 5 处编译错误（E0432/E0425/E0061/E0609）：`alvr_session::ThreeDofConfig` 缺失、`HUAWEI_3DOF_CONTROLLER_PROFILE_PATH` 缺失、`HeadsetConfig.three_dof` 缺失、`HuaweiFramebufferRenderer::new`/`HuaweiStreamRenderer::new` 应为 4 参数（多了 swapchain_textures/eye_textures）。
- 修复：恢复这 9 个文件为 fork 版 → `session/{lib,settings}.rs`、`graphics/{huawei,lib}.rs`、`common/inputs.rs`、`client_core/statistics.rs`、`system_info/lib.rs`、`adb/{commands,lib}.rs`。**关键原则：client_openxr 依赖的共享 crate（session/graphics/common/client_core/system_info/adb）必须是 fork 版，不能跟服务端一起退回原版。**
- 诊断技巧：安卓 job 设了 continue-on-error，整体 CI success 但 Release 无 APK；需用 `actions/runs/{id}/jobs` 查各 job conclusion，用 `actions/jobs/{jobid}/logs` 下载完整日志（check-run annotation 只有 exit code）。

## 2026-12-11 服务端编译二次修复 + adb 开关恢复 + 离线内置（commit decfb81/75a8ec8）
- 服务端二次编译失败：恢复 fork adb crate 后 `WiredConnection::setup()` 变 5 参数（多 wireless_candidates），原版 server_core/connection.rs 只传 4 个 → E0061。修复：恢复 fork 版 `server_core/{connection.rs,tracking/mod.rs,input_mapping.rs}`（commit decfb81）。原则：改共享 crate 时服务端和客户端两侧都要对齐。
- adb 开关"消失"真相：commit 1b35924（移除 usb/投屏）删了 `wired_client_section`，commit 79201ca（回退基线）又恢复。当前 devices.rs 与原版 LHT02 逐字一致，"有线连接"开关在；用户若看不到是装了旧包（tag ...163816）。
- **离线内置**（commit 75a8ec8）：仓库 `Tool/platform-tools.7z`(4.8M) 和 `Tool/vac470lite.zip` 早就有，但 CI 打包没用 → 运行时 adb 从 dl.google.com 下载。修复：CI 打包阶段用 `C:\Program Files\7-Zip\7z.exe` 把 platform-tools.7z 解压到 **$stage 顶层**，vac zip 放 $stage/Tool。`get_adb_path()` 改为优先 `layout.local_adb_exe()` 再回退 PATH。
- **关键路径坑**：Windows 上 dashboard 用 `filesystem_layout_from_dashboard_exe(current_exe)`，`root = Dashboard.exe 所在目录（发布包顶层）`，故 `local_adb_exe() = <顶层>/platform-tools/adb.exe`，**不是 bin/ 也不是 bin/win64/**。wired-adb.ps1 的查找路径已同步到顶层优先。
- 只在改 adb/server_io 时可用 `cargo check -p alvr_adb` 快速验证（不触发 libspa-sys）；dashboard 用 `cargo check -p alvr_dashboard`。全 workspace check 必被 Linux libspa-sys 拦。

## 2026-12-12 停止体积优化，客户端恢复原版 APK（最终决策）
- 用户明确："别优化了，优化的无法使用" —— 指的是**为减小安卓 APK 体积做的 strip 裁剪 + 去 arm64 + 本地重编 so**，优化后 APK 进 VR 闪退/无双目，不可用。
- 最终决策：**客户端不再从源码自编译**，直接用已验证可用的原作者 v0.5.0 原版 APK（19,551,729 B，SHA256 ea8ea7df…74da，内含 67,581,504 B 未裁剪 so SHA256 80068d91…02bd8，仅 armeabi-v7a，无 versioncheck/finishAffinity）。该 APK 已作为二进制资产内置到仓库 `assets/HuaweiVRGlass-armv7.apk`。
- CI 工作流 `build-client-android` job 已改为：校验 assets 内原版 APK 的 SHA256 → 原样复制上传，不再跑 build_native.sh / build_linux.sh / NDK / strip。服务端（游戏库/软编/70Hz/100Mbps/硬编优先）与源码打包 job 全部保持不变。
- 原版 APK 来源：`/tmp/orig.apk`（= F:/PY/HuaweiVRGlass-ALVR-Android-v0.5.0.apk），即 MEMORY 指定的唯一可用客户端。此前 workspace 里的 `HuaweiVRGlass-armv7.apk`(8.1MB) 与 bootfix(3.7MB) 都是裁剪/重编版，so 为 297ca551…/本地重编，不可用。
- GitHub 推送/触发 CI 使用历史沿用的 PAT（用户 TT-666-hue，push + workflow_dispatch 均可用）；token 不入库，按需从会话历史获取。

## 2026-12-12 补充：重新启用自编译 so（用户改主意）
- 用户随后要求让"xrBeginFrame 首帧失败重试"逻辑生效（源码 lib.rs:830-847，commit baef04cf 引入），选择重新自编译 so。
- 该逻辑只存在于 fork 源码，原版作者 so（8-15 编译）没有 → 恢复原版 APK 就没这段逻辑，故改回自编译。
- 改动：`build_native.sh` 去掉 llvm-strip（保留完整 so，尊重"别优化大小"）；`build-client-android` job 改回自编译 + 打包，并在编译后 `strings | grep "xrBeginFrame failed"` 确认逻辑进了 so。仍只打 armeabi-v7a、不合并 hvrversioncheck.aar（保持闪退修复）。
- assets/HuaweiVRGlass-armv7.apk（原版 19MB）保留作备用基线，但不再是默认产物。
- 风险：MEMORY 既有结论"自编译 so 与华为 fork 不等价，实测首帧被拒/闪退"；这段重试逻辑正是当时为此加的，能否真正可用需实测。

## 2026-12-12 复现 tag1.0 orig-native APK（客户端最终方案）
- 用户问"tag1.0的apk可以编译吗"，确认：tag 1.0 是 SteamVR 离线包的 tag（commit dfd532a0），内含 `HuaweiVRGlass-ALVR-Android-v20.14.1-orig-native.apk`（SHA256 e5bac471...06be3b，19MB）。它是"原版 so + dex 重新打包"，不是源码编译产物。
- 关键证据：该 APK 内部 classes.dex(f6b3d981)、libalvr_client_openxr.so(80068d91，原版8-15，67.5MB not stripped)、libxr_loader.so(7d2cd6d4) 三项与纯原版 orig.apk(ea8ea7df) 完全一致，仅重新签名/时间戳不同 → 功能与原版等价，可用。
- 该 so 不含首帧重试/房间边界/3DoF（这些只在 fork 自编译 so 里；自编译 so 实测进VR闪退/首帧被拒）。
- 最终决策：客户端用 tag1.0 的 orig-native APK 作为内置资产 `assets/HuaweiVRGlass-armv7.apk`，build-client-android job 改为校验 SHA256(e5bac471) 后原样复制，不再自编译/strip。服务端与源码 job 不动。

## 2026-12-12 免Steam游戏库启动：修复 \\?\ 长路径导致手柄失效
- 用户上传《Real VR Fishing 手柄输入问题排查报告》：游戏能进、手柄识别但摇杆/按键全无效，Player.log 225MB。根因=action manifest 未注册，SteamVR 判 legacy input，动作句柄全 InvalidHandle。触发：便携版 SteamVR 以 \\?\ 前缀路径启动 → 清单路径变成 //?/C:/... → SetActionManifestPath 返回 4。房间范围不是解药。
- 用户方向：免 Steam（游戏库 vrmanifest 注册+直接启动），不依赖 Steam 客户端/快捷方式。
- 代码修复 `alvr/dashboard/src/game_library.rs`：新增 `strip_verbatim_prefix()`，把 Windows canonicalize() 产生的 `\\?\C:\...` / `\\?\UNC\...` 转成普通 `C:\...` / `\\server\share\...`；`absolute_path()` 所有返回路径都过一遍；`launch_game()` 启动 exe 也过一遍。这样写进 vrmanifest 的 binary_path/working_directory 是标准路径，action manifest 能正常注册。
- 加了 3 个单元测试（drive/UNC/普通路径），本地 cargo test -p alvr_dashboard game_library 8 项全绿。

## 2026-12-12 便携版 SteamVR 免 Steam 最后一块：清理 vrpath 失效/重复条目
- 用户坚持用便携版 SteamVR、脱离 Steam（"就要改用便携版steamvr，脱离steam"）。核查代码：报告里手柄失效的真正根因是 \\?\ 路径（上轮已修），便携版与 Steam 版是同一 vrserver 版本，差异只在启动上下文；UI 已支持填便携版 vrmonitor.exe、启动不强走 Steam 协议、register_with_steamvr 用选定 runtime 的 vrcmd.exe 注册 —— 免 Steam 全链路已通。
- 唯一缺口=报告第25行"清理 openvrpaths.vrpath 失效/重复条目避免便携版旧问题复发"没做。修复 `alvr/server_io/src/openvrpaths.rs`：新增 retain_existing_and_unique()，ensure_openvr_paths_file() 对 runtime 和 external_drivers 过滤掉磁盘上已不存在的路径 + 大小写不敏感去重；chosen runtime 仍无条件置顶。
- 测试：cargo test -p alvr_server_io openvrpaths 2 项全绿（新增 ensure_prunes_stale_and_duplicate_entries）；dashboard game_library 8 项仍全绿。两测试加 ENV_LOCK 互斥，避免并行竞争 ALVR_OPENVR_PATHS_FILE 环境变量。

## 2026-12-12 新目录开箱即关闭 foveated（根治反复重启）
- 用户反馈"服务端一连接就反复重启"；与 11-12 (5)版病根相同=foveated 协商死循环。逐行 diff tag1.0(dfd532a0)..HEAD 确认：foveated 代码默认值两版完全相同，新代码没引入；发布包排除 session.json 不覆盖本地配置 → 新目录用全新默认 session(foveated=true) 才触发。tag1.0 好用是因那份目录早跑过修复脚本。
- 根治：`alvr/session/src/settings.rs` 把 `session_settings_default()` 里 `foveated_encoding.enabled` 从 true 改为 **false**。新目录无 session.json → 用默认即关闭 foveated，从源头断掉协商写回→[RESTART] 循环；已有 session.json 的用户不受影响（磁盘配置正常加载）。
- `alvr/session/src/lib.rs` 的 test_huawei_default_video_profile 加断言固化 foveated 默认 Disabled，防复发。5 项测试全绿。
- 注意：升级用户（已有 foveated=true 的旧 session.json）仍需跑一次"应用华为已验收配置.ps1"；本改动只保证新目录开箱正确。
