[CmdletBinding()]
param(
    [ValidateSet('Hardware', 'Software')]
    [string]$Mode = 'Hardware',
    [string]$DashboardUrl = 'http://127.0.0.1:8082',
    [double]$HardwareScale = 1.0,
    [double]$SoftwareScale = 0.6,
    [int]$HardwareBitrateMbps = 14,
    [int]$SoftwareBitrateMbps = 20
)

# One-shot fix for the RTX 2070 Super (Turing) PC + Huawei VR Glass (Kirin 9000 phone) pair.
#
# Two problems this addresses:
#   1. "hardware encoding failed" on RTX 2070S:
#      The old Steam Deck/AMD profile left force_software_encoding = true in session.json, so the
#      driver skipped NVENC completely. The old profile could also leave preferred_codec = HEVC/AV1;
#      Turing has no AV1 encoder and the Huawei HiSilicon decoder only reliably handles H.264 AVC.
#      => Mode Hardware forces codec H264, 8-bit, SDR (no HDR/10-bit) and force_sw = false.
#   2. "software stream incomplete" on Kirin 9000:
#      Too-high transcoding resolution (or 10-bit/HDR) exceeds what the Huawei runtime decodes,
#      showing a cropped/partial picture. Mode Software uses a conservative H.264 8-bit profile.
#
# Requires: ALVR Dashboard running. Send over the local dashboard API; no rebuild needed.
# To take effect, restart SteamVR from the dashboard after running.

$ErrorActionPreference = 'Stop'

function New-AlvrPath {
    param([Parameter(Mandatory)][string[]]$Names)
    @($Names | ForEach-Object { @{ Name = $_ } })
}

# Settings shared by both modes: H.264 AVC, 8-bit, SDR, fixed foveation off. The Huawei runtime
# decrypts only the HiSilicon AVC path; HEVC/AV1 or 10-bit will decode partially or not at all.
$values = @(
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'preferred_codec', 'variant')
        value = 'H264'
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'use_10bit')
        value = $false
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'server_overrides_use_10bit')
        value = $true
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'hdr', 'enable_hdr')
        value = $false
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'hdr', 'server_overrides_enable_hdr')
        value = $true
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'foveated_encoding', 'enabled')
        value = $false
    },
    @{
        path  = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'variant')
        value = 'Scale'
    }
)

if ($Mode -eq 'Hardware') {
    # Let the driver pick NVENC first (AMF will fail on NVIDIA and is skipped automatically).
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'software', 'force_software_encoding')
        value = $false
    }
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'Scale')
        value = $HardwareScale
    }
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'bitrate', 'mode', 'ConstantMbps')
        value = $HardwareBitrateMbps
    }
}
else {
    # Software fallback: keep resolution conservative so Kirin 9000 decodes the full frame.
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'encoder_config', 'software', 'force_software_encoding')
        value = $true
    }
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'transcoding_view_resolution', 'Scale')
        value = $SoftwareScale
    }
    $values += @{
        path  = New-AlvrPath @('session_settings', 'video', 'bitrate', 'mode', 'ConstantMbps')
        value = $SoftwareBitrateMbps
    }
}

$headers = @{ 'X-ALVR' = 'true' }
$body = @{ SetValues = $values } | ConvertTo-Json -Depth 15 -Compress
$uri = "$($DashboardUrl.TrimEnd('/'))/api/dashboard-request"

try {
    Invoke-WebRequest -Uri $uri -Method Post -Headers $headers -ContentType 'application/json' -TimeoutSec 5 -Body $body | Out-Null
}
catch {
    throw "Cannot reach ALVR dashboard at $DashboardUrl. Start 'ALVR Dashboard.exe' first. Original error: $($_.Exception.Message)"
}

if ($Mode -eq 'Hardware') {
    Write-Host "Applied HARDWARE profile: H.264 8-bit SDR, NVENC enabled (force_sw=false), resolution scale $HardwareScale, $HardwareBitrateMbps Mbps."
}
else {
    Write-Host "Applied SOFTWARE fallback: H.264 8-bit SDR, force_sw=true, conservative resolution scale $SoftwareScale, $SoftwareBitrateMbps Mbps."
}
Write-Host 'Restart SteamVR from the dashboard so the driver reloads the encoder settings.'
