# CI 编译与上传配置说明

工作流：`.github/workflows/build-huawei-windows.yml`

它做三件事：

1. **服务端（Windows，核心产物）**：`cargo xtask build-streamer --platform windows --ci --gpl`
   —— 内置 x264 软编后端（`VideoEncoderSW`）+ 本次修复的 NVENC 错误信息；注入华为专版脚本后打包成 `HuaweiVRGlass-ALVR-Windows.zip`。
2. **客户端（Android 华为魔改，可选）**：需私有 SDK，通过私有 Release + PAT 提供。
3. **发布**：推送 `v*` / `huawei-vr-glass-v*` 标签，或手动触发时勾选发布，把产物上传到 GitHub Release。

---

## 一、必读：两个技术前提

### 1. 占位 crate 会自动重建（无需你配置）

仓库根 `Cargo.toml` 有：

```toml
[patch.crates-io]
wgpu-hal = { path = "deps/wgpu-hal-huawei" }
```

但 `deps/wgpu-hal-huawei` 和 `deps/openxrs-huawei` 被 `.gitignore` 的 `deps` 规则排除，**不在 git 里**。干净 checkout 后所有 `cargo` 命令都会失败。工作流在每个 job 构建前自动运行 `scripts/huawei/prepare_placeholder_crates.py`，从 crates.io 下载官方源码（wgpu-hal 24.0.0 / openxr 0.18.0 / openxr-sys 0.10.0）并注入空特性，重建占位目录。这一步已实测可让依赖解析通过。

> 占位 crate 与真实华为 fork **不等价**，仅用于“能编译”。这也是本项目客户端不能用本机重编 `.so`、必须用原作者二进制的原因（见 `.workbuddy/memory/2026-10-25.md`）。

### 2. 私有 SDK 二进制放私有 Release，不放 Secret

客户端需要 3 个 MB 级二进制（`libxr_loader.so` / `hvrbridge.jar` / `hvrprompt.aar`）。GitHub Secret 单值上限约 64KB，**装不下**。所以：

- **Secret 只放 PAT**（文本，很小）；
- **二进制放一个私有仓库的 Release 资产**，CI 用 PAT 下载。

客户端 job 是**可选的**：没有配置 PAT 时会自动跳过，不影响服务端构建与发布。

---

## 二、配置（只需服务端 / Release）

最少配置，发到本仓库即可，用内置 `GITHUB_TOKEN`：

- 无需任何 Secret。
- `permissions: contents: write` 已在工作流中设置。

推送标签即可触发发布：

```bash
git tag huawei-vr-glass-v0.5.1 && git push origin huawei-vr-glass-v0.5.1
```

若要发到**另一个仓库**（例如 README 下载链接指向的仓库），到 Settings → Secrets and variables → Actions 添加：

| 名称 | 类型 | 值 |
|------|------|-----|
| `RELEASE_PAT` | Secret | 有目标仓库写权限的 PAT（classic 需 `repo`；fine-grained 需 `Contents: write`） |
| `RELEASE_REPO` | Variable | 目标仓库，如 `owner/HuaweiVRGlass-ALVR` |

工作流用 `${{ secrets.RELEASE_PAT || secrets.GITHUB_TOKEN }}`，未设 `RELEASE_PAT` 时自动回退到内置 token。

---

## 三、配置（可选：Android 客户端）

### 步骤 1：准备私有 SDK 包

在有华为私有 SDK 的开发机上运行：

```powershell
# 只收集 3 个必需二进制（客户端编译将用占位 openxrs）
.\scripts\huawei\collect-private-sdk.ps1 -SdkRoot 'F:\PY\sdk' -Output 'D:\huawei-sdk-private.zip'

# 若有真实 openxrs-huawei fork，一并收集（推荐）
.\scripts\huawei\collect-private-sdk.ps1 -SdkRoot 'F:\PY\sdk' -OpenXRSRoot 'F:\PY\openxrs-huawei' -Output 'D:\huawei-sdk-private.zip'
```

脚本会逐个校验 SHA-256（哈希来自现有构建脚本），任一不符即报错，避免打包错版本。

### 步骤 2：上传为私有 Release

SDK 必须放**私有仓库**（公开仓库会把私有二进制泄露）：

```bash
# 建一个私有仓库，例如 owner/huawei-sdk-private
gh release create huawei-sdk-private D:/huawei-sdk-private.zip \
  --repo owner/huawei-sdk-private --title "Huawei SDK" --private
```

后续更新用：

```bash
gh release upload huawei-sdk-private D:/huawei-sdk-private.zip \
  --repo owner/huawei-sdk-private --clobber
```

### 步骤 3：配置 Secret / Variable

| 名称 | 类型 | 值 |
|------|------|-----|
| `SDK_PAT` | Secret | 能读取上述私有仓库的 PAT（fine-grained 只需 `Contents: read`） |
| `SDK_REPO` | Variable | 私有 SDK 仓库，如 `owner/huawei-sdk-private` |
| `SDK_TAG` | Variable | Release 标签，默认 `huawei-sdk-private` |

SDK 资产文件名**必须**是 `huawei-sdk-private.zip`（工作流按此 pattern 下载）。

---

## 四、触发方式

- **手动**：Actions 页 → “Build Huawei VR Glass ALVR” → Run workflow。可填 tag、标题、是否预发布、是否构建客户端（`build_client`）。
- **自动**：推送 `v*` 或 `huawei-vr-glass-v*` 标签，自动构建并发布 Release（客户端按是否配置 `SDK_PAT` 决定）。

---

## 五、安全提醒

- 任何 PAT 都**不要**明文写进仓库文件。对话中出现过的 token 应视为已泄露，尽快在 GitHub Settings 中撤销并重新生成。
- 优先用 fine-grained PAT，权限最小化：发布 token 只需目标仓库 `Contents: write`；SDK token 只需 SDK 仓库 `Contents: read`。
- 私有 SDK 仓库务必设为 private；不要上传到公开 Release。
