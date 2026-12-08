#Requires -Version 5.1
<#
    collect-private-sdk.ps1

    在“有华为私有 SDK 的开发机”上运行，把 CI 编译魔改客户端所需的私有文件
    收集、校验、打包成 huawei-sdk-private.zip，供上传到私有 GitHub Release。

    为什么不用 GitHub Secret：这些是 MB 级二进制，Secret 单值上限约 64KB，
    放不下；必须放私有 Release，CI 用 SDK_PAT（fine-grained token）下载。

    收集的 4 类私有输入（路径与哈希均来自 scripts/huawei 现有脚本）：
      1. libxr_loader.so (armeabi-v7a)  -> prepare-huawei-openxr.ps1 校验
      2. hvrbridge.jar                  -> build-android.ps1 校验
      3. hvrprompt.aar                  -> build-android.ps1 校验
      4. deps/openxrs-huawei/{openxr,sys} 私有 fork（可选，若有则带上）

    用法：
        .\\collect-private-sdk.ps1 -SdkRoot 'F:\\PY\\sdk' -Output 'D:\\huawei-sdk-private.zip'
        # 若有真实 openxrs-huawei fork：
        .\\collect-private-sdk.ps1 -SdkRoot 'F:\\PY\\sdk' -OpenXRSRoot 'F:\\PY\\openxrs-huawei'

    随后把 zip 上传为私有 Release 资产：
        gh release create huawei-sdk-private huawei-sdk-private.zip --repo <你的私有仓库> --private
        # 或：gh release upload huawei-sdk-private huawei-sdk-private.zip --repo <私有仓库>
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$SdkRoot,
    [string]$OpenXRSRoot,
    [string]$Output = (Join-Path $PSScriptRoot 'huawei-sdk-private.zip')
)

$ErrorActionPreference = 'Stop'

$expected = @(
    @{
        Label  = '华为 OpenXR loader (armeabi-v7a)'
        Source = Join-Path $SdkRoot 'hvrsdk-openxr-3.5.0.79\sdkDemo\HVRSDK_XrDemo\jni\armeabi-v7a\libxr_loader.so'
        Hash   = '7D2CD6D4A4F2C674CC96C53F35625DE0AB7D11171046B18E0DBAF87496E1B337'
        Entry  = 'sdk\hvrsdk-openxr-3.5.0.79\sdkDemo\HVRSDK_XrDemo\jni\armeabi-v7a\libxr_loader.so'
    },
    @{
        Label  = 'hvrbridge.jar'
        Source = Join-Path $SdkRoot 'hvrsdk-openxr-3.5.0.79\sdkDemo\HVRSDK_XrDemo\libs\hvrbridge.jar'
        Hash   = '76DED95D6FAC94ADE69DE24B364FCD78849E181377CDD3BE32267781B3A540F1'
        Entry  = 'sdk\hvrsdk-openxr-3.5.0.79\sdkDemo\HVRSDK_XrDemo\libs\hvrbridge.jar'
    },
    @{
        Label  = 'hvrprompt.aar'
        Source = Join-Path $SdkRoot 'vrsdk-3.5.0.68\unityPlugin_0930NewPackage\Plugins\Android\hvrprompt.aar'
        Hash   = 'C1DAA950A17AD27928E491130EBBAE67DEA426CC1C2495A6C5992D1FFA407F8A'
        Entry  = 'sdk\vrsdk-3.5.0.68\unityPlugin_0930NewPackage\Plugins\Android\hvrprompt.aar'
    }
)

$work = Join-Path ([System.IO.Path]::GetTempPath()) ("huawei-sdk-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work -Force | Out-Null

try {
    foreach ($item in $expected) {
        if (-not (Test-Path -LiteralPath $item.Source -PathType Leaf)) {
            throw "缺少文件：$($item.Label)`n  $($item.Source)"
        }
        $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $item.Source).Hash
        if ($actual -ne $item.Hash) {
            throw "$($item.Label) 校验失败：`n  期望 $($item.Hash)`n  实际 $actual"
        }
        $dest = Join-Path $work $item.Entry
        New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
        Copy-Item -LiteralPath $item.Source -Destination $dest -Force
        Write-Host "已收集：$($item.Label)"
    }

    if ($OpenXRSRoot -and (Test-Path -LiteralPath $OpenXRSRoot -PathType Container)) {
        foreach ($sub in @('openxr', 'sys')) {
            $src = Join-Path $OpenXRSRoot $sub
            if (-not (Test-Path -LiteralPath $src -PathType Container)) {
                Write-Warning "未找到 openxrs-huawei/$sub，跳过（将用占位 crate 代替）"
                continue
            }
            $dest = Join-Path $work "deps\openxrs-huawei\$sub"
            New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
            Copy-Item -LiteralPath $src -Destination $dest -Recurse -Force
            Write-Host "已收集：openxrs-huawei/$sub"
        }
    } else {
        Write-Warning '未提供 -OpenXRSRoot：zip 不含真实 openxrs fork，CI 将用官方占位 crate（客户端可能无法编译）。'
    }

    $outputFull = [System.IO.Path]::GetFullPath($Output)
    $outDir = Split-Path -Parent $outputFull
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    if (Test-Path -LiteralPath $outputFull) { Remove-Item -LiteralPath $outputFull -Force }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::CreateFromDirectory($work, $outputFull)

    Write-Host ""
    Write-Host "打包完成：$outputFull"
    Write-Host "SHA256：$((Get-FileHash -Algorithm SHA256 -LiteralPath $outputFull).Hash)"
    Write-Host ""
    Write-Host "下一步：上传到私有 Release（示例）"
    Write-Host "  gh release create huawei-sdk-private $outputFull --repo <私有仓库> --private"
}
finally {
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}
