#!/usr/bin/env python3
"""
prepare_placeholder_crates.py

重建被 .gitignore 排除的“占位依赖 crate”，让干净 checkout 也能通过 cargo 依赖解析与编译。

背景（见 .workbuddy/memory/2026-10-24.md）：
  - 华为私有 fork（deps/wgpu-hal-huawei、deps/openxrs-huawei/{openxr,sys}）已丢失；
    本机一直用 crates.io 官方版 + 注入空特性（huawei-vr-egl / huawei-loader-linked /
    huawei-openxr-1-0-3）占位。
  - 根 Cargo.toml 有 [patch.crates-io] wgpu-hal = { path = "deps/wgpu-hal-huawei" }，
    该目录不在 git -> 干净 checkout 后所有 cargo 命令都会失败：
    "patch location ... does not contain packages matching wgpu-hal"。
  - 这些目录被 .gitignore 的 `deps` 规则排除，无法随仓库提交。

本脚本在 CI 构建前从 crates.io 下载官方源码并注入空特性，重建占位目录。
占位 crate 与真实华为 fork 不等价，仅用于“能编译”；客户端 APK 必须用原作者二进制。

用法：
    python3 scripts/huawei/prepare_placeholder_crates.py
    python3 scripts/huawei/prepare_placeholder_crates.py --include-openxrs   # Android 客户端编译
    python3 scripts/huawei/prepare_placeholder_crates.py --verify            # 仅校验，不下载
"""

import argparse
import os
import re
import shutil
import sys
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

# Windows 控制台默认编码可能是 cp1252/GBK，中文 print 会抛 UnicodeEncodeError
# 导致脚本在第一行输出就秒退（CI 里表现为 2 秒内失败）。强制 UTF-8 + 容错替换。
for _stream in (sys.stdout, sys.stderr):
    try:
        _stream.reconfigure(encoding="utf-8", errors="replace")
    except (AttributeError, ValueError):
        pass

REPO_ROOT = Path(__file__).resolve().parents[2]
DEPS_ROOT = REPO_ROOT / "deps"
CRATES_BASE = "https://static.crates.io/crates"

# crate 版本必须与 Cargo.lock 一致
WGPU_HAL = {
    "name": "wgpu-hal",
    "version": "24.0.0",
    "target": DEPS_ROOT / "wgpu-hal-huawei",
    "features": ["huawei-vr-egl"],
}
OPENXRS = [
    {
        "name": "openxr",
        "version": "0.18.0",
        "target": DEPS_ROOT / "openxrs-huawei" / "openxr",
        "features": ["huawei-loader-linked", "huawei-openxr-1-0-3"],
        "huawei_openxr_api_version": True,
    },
    {
        "name": "openxr-sys",
        "version": "0.10.0",
        "target": DEPS_ROOT / "openxrs-huawei" / "sys",
        "features": [],
    },
]


def add_empty_features(manifest: Path, features):
    if not features:
        return
    text = manifest.read_text(encoding="utf-8")
    for feat in features:
        if re.search(rf"(?m)^\s*{re.escape(feat)}\s*=", text):
            print(f"    特性 {feat} 已存在，跳过")
            continue
        if not re.search(r"(?m)^\[features\]\s*$", text):
            raise RuntimeError(f"{manifest} 找不到 [features] 段，无法注入 {feat}")
        text = re.sub(
            r"(?m)^(\[features\])\s*$",
            lambda m: m.group(1) + "\n" + f"{feat} = []",
            text,
            count=1,
        )
        print(f"    注入空特性：{feat}")
    manifest.write_text(text, encoding="utf-8")


def patch_openxr_api_version(crate_root: Path):
    """华为运行时只接受 OpenXR 1.0.3。

    官方 openxr 0.18 的 CURRENT_API_VERSION 是 1.0.31，实例创建会被运行时以
    XR_ERROR_API_VERSION_UNSUPPORTED 拒绝，客户端随后被 VrFramework 的 VrMonitor
    强制结束。这里给 openxr crate 的 huawei-openxr-1-0-3 特性补上真实语义。
    """
    lib_rs = crate_root / "src" / "lib.rs"
    text = lib_rs.read_text(encoding="utf-8")
    if "huawei-openxr-1-0-3" in text and "Version::new(1, 0, 3)" in text.replace(" ", ""):
        print("    CURRENT_API_VERSION 覆盖已存在，跳过")
        return

    text = re.sub(r"\bCURRENT_API_VERSION,\s*", "", text, count=1)
    text += """
// 华为 VR 运行时只接受 OpenXR 1.0.3，官方 crate 默认请求 1.0.31 会被拒绝。
#[cfg(feature = "huawei-openxr-1-0-3")]
pub const CURRENT_API_VERSION: Version = Version::new(1, 0, 3);
#[cfg(not(feature = "huawei-openxr-1-0-3"))]
pub use sys::CURRENT_API_VERSION;
"""
    lib_rs.write_text(text, encoding="utf-8")
    print("    已把 huawei-openxr-1-0-3 的 API 版本固定为 1.0.3")


def restore(spec, verify_only=False):
    name, version, target = spec["name"], spec["version"], spec["target"]
    print(f"=== 占位 crate: {name} {version} ===")

    # 安全：目标必须在 deps 目录内
    full_target = Path(os.path.abspath(str(target)))
    full_deps = Path(os.path.abspath(str(DEPS_ROOT)))
    if full_deps not in full_target.parents:
        raise RuntimeError(f"拒绝写入 deps 目录之外：{full_target}")

    if verify_only:
        manifest = full_target / "Cargo.toml"
        ok = manifest.is_file()
        print(f"    [verify] {'OK ' + str(manifest) if ok else '缺失 ' + str(manifest)}")
        return ok

    url = f"{CRATES_BASE}/{name}/{name}-{version}.crate"
    print(f"    下载：{url}")
    # 网络偶发 502/超时，重试几次
    data = b""
    last_err = None
    for attempt in range(1, 6):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "alvr-ci-placeholder/1.0"})
            with urllib.request.urlopen(req, timeout=120) as resp:
                data = resp.read()
            if data:
                break
            last_err = RuntimeError("下载内容为空")
        except Exception as exc:  # noqa: BLE001
            last_err = exc
            print(f"    第 {attempt} 次下载失败：{exc}；重试中…")
            time.sleep(2 * attempt)
    if not data:
        raise RuntimeError(f"下载失败（重试 5 次）：{url}；最后错误：{last_err}")

    with tempfile.TemporaryDirectory() as td:
        crate_file = Path(td) / f"{name}-{version}.crate"
        crate_file.write_bytes(data)
        extract = Path(td) / "src"
        extract.mkdir()
        with tarfile.open(crate_file, "r:gz") as tf:
            tf.extractall(extract)
        unpacked = extract / f"{name}-{version}"
        if not unpacked.is_dir():
            raise RuntimeError(f"解压后未找到目录：{unpacked}")

        if full_target.exists():
            shutil.rmtree(full_target)
        full_target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(unpacked, full_target)

    add_empty_features(full_target / "Cargo.toml", spec.get("features", []))
    if spec.get("huawei_openxr_api_version"):
        patch_openxr_api_version(full_target)
    print(f"    已就绪：{full_target}")
    return True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--include-openxrs",
        action="store_true",
        help="同时重建 openxrs-huawei（仅 Android 客户端编译需要）",
    )
    ap.add_argument(
        "--verify",
        action="store_true",
        help="仅校验占位 crate 是否存在，不下载",
    )
    args = ap.parse_args()

    specs = [WGPU_HAL] + (OPENXRS if args.include_openxrs else [])
    results = [restore(s, args.verify) for s in specs]

    print()
    if args.verify:
        if all(results):
            print("占位 crate 校验通过。")
            return 0
        print("占位 crate 缺失，请去掉 --verify 运行以重建。")
        return 1

    print("占位 crate 重建完成，可用于 cargo 依赖解析/编译。")
    if not args.include_openxrs:
        print("提示：Android 客户端编译需加 --include-openxrs 以重建 openxrs-huawei。")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(2)
