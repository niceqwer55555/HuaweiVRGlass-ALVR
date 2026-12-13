[CmdletBinding()]
param(
    [string]$DashboardUrl = 'http://127.0.0.1:8082'
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

function New-AlvrPath {
    param([Parameter(Mandatory)][string[]]$Names)

    @($Names | ForEach-Object { @{ Name = $_ } })
}

$values = @(
    @{
        path = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'variant')
        value = 'Scale'
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'Scale')
        value = 1.0
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'emulated_headset_view_resolution', 'variant')
        value = 'Scale'
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'emulated_headset_view_resolution', 'Scale')
        value = 1.0
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'preferred_fps')
        value = 70.0
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'bitrate', 'mode', 'ConstantMbps')
        value = 100
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'preferred_codec', 'variant')
        value = 'H264'
    },
    # Huawei runtime (HiSilicon AVC decoder) only reliably handles H.264. Keep 10-bit/HDR off so
    # the PC never negotiates an HEVC/10-bit stream the headset cannot decode.
    @{
        path = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'use_10bit')
        value = $false
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'server_overrides_use_10bit')
        value = $true
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'hdr', 'enable_hdr')
        value = $false
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'hdr', 'server_overrides_enable_hdr')
        value = $true
    },
    # Critical: clear the software-encoding override left behind by the old AMD/Steam Deck setup.
    # If this stays true the driver skips NVENC entirely, which looks like "hardware encoding failed".
    @{
        path = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'software', 'force_software_encoding')
        value = $false
    },
    # 顶层 openvr_config 与 video.foveated_encoding 必须同时关闭：只改嵌套开关时，服务端协商
    # 会写回 foveated=true，华为客户端不支持 foveated，握手失败后 Dashboard 反复重启服务端。
    @{
        path = New-AlvrPath @('openvr_config', 'enable_foveated_encoding')
        value = $false
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'foveated_encoding', 'enabled')
        value = $false
    },
    @{
        path = New-AlvrPath @('session_settings', 'video', 'max_buffering_frames')
        value = 1.0
    },
    @{
        path = New-AlvrPath @('session_settings', 'connection', 'stream_protocol', 'variant')
        value = 'Tcp'
    },
    @{
        path = New-AlvrPath @('session_settings', 'connection', 'max_queued_server_video_frames')
        value = 1
    },
    # Keep the controllers as a single pair of plain oculus_touch devices. Hand-skeleton
    # registers a SECOND pair of full hand trackers, which makes SteamVR remap the
    # oculus_touch binding to hand gestures and breaks trigger-to-teleport (Real VR Fishing).
    # This matches the Huawei PC assistant binding. Controllers is itself a Switch, so its
    # fields live under 'content'; hand_skeleton is a nested Switch whose toggle is 'enabled'.
    # set_values() bails on the FIRST missing path segment and then Rolls back the ENTIRE batch,
    # so a wrong path here used to make every other setting (including the foveated-off fix)
    # silently fail to apply -- which brought back the foveated handshake restart loop.
    @{
        path = New-AlvrPath @('session_settings', 'headset', 'controllers', 'content', 'hand_skeleton', 'enabled')
        value = $false
    }
)

$headers = @{ 'X-ALVR' = 'true' }
$requestBody = @{ SetValues = $values } | ConvertTo-Json -Depth 15 -Compress
$requestUri = "$($DashboardUrl.TrimEnd('/'))/api/dashboard-request"

try {
    Invoke-WebRequest `
        -Uri $requestUri `
        -Method Post `
        -Headers $headers `
        -ContentType 'application/json' `
        -TimeoutSec 5 `
        -Body $requestBody |
        Out-Null
}
catch {
    throw "无法连接 ALVR 服务端。请先启动 ALVR Dashboard.exe 和 SteamVR，再运行本脚本。原始错误：$($_.Exception.Message)"
}

Write-Host '已应用 Huawei VR Glass Runtime 比例配置：'
Write-Host '  串流：Runtime 推荐分辨率 1.0x（当前实际对齐为 1536x1536/眼），H.264，100 Mbps'
Write-Host '  显示目标：Runtime 推荐分辨率 1.0x，首选 70 Hz，固定注视点编码关闭（顶层+嵌套）'
Write-Host '  延迟：客户端缓冲 1 帧，PC 待发送队列 1 帧，TCP'
Write-Host '  手柄：关闭手部骨骼追踪，SteamVR 保持纯 oculus_touch 绑定（扳机瞬移正常，与 PC 助手一致）'
Write-Host '请在 Dashboard 中重启 SteamVR，使分辨率、刷新率和手柄绑定生效。'
