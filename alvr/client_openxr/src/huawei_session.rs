// HUAWEI VR Glass helpers.
//
// The proven client only supports the 6DoF session and its
// "/interaction_profiles/huawei/6dof_controller" profile. Tracking-degree detection and the 3DoF
// profile were removed: the original working .so never contained them, and registering a second
// profile makes libvrsdk.so crash while attaching action sets.

use alvr_common::info;

// The physical Huawei VR Glass panel and the runtime compositor both run at 70 Hz, and HVRSDK 3.5
// does not expose XR_FB_display_refresh_rate, so 70 Hz is the only rate the runtime can actually
// present. The rate the client advertises also becomes the server's frame pacing target
// (refresh_rate_hint -> duration_until_next_vsync), i.e. it is the video framerate that reaches
// the headset. Streaming at half the panel rate is often the only way to keep a software encoder
// realtime, so let it be overridden without rebuilding the APK:
//
//     adb shell setprop debug.alvr.refresh_rate 35
pub const DEFAULT_REFRESH_RATE: f32 = 70.0;
const REFRESH_RATE_OVERRIDE_PROPERTIES: [&str; 2] =
    ["debug.alvr.refresh_rate", "persist.alvr.refresh_rate"];

fn refresh_rate_from_value(value: &str) -> Option<f32> {
    let rate = value.trim().parse::<f32>().ok()?;

    // Anything outside this window is a typo, not a framerate.
    (1.0..=240.0).contains(&rate).then_some(rate)
}

#[cfg(target_os = "android")]
fn system_property(name: &str) -> Option<String> {
    extern "C" {
        fn __system_property_get(
            name: *const libc::c_char,
            value: *mut libc::c_char,
        ) -> libc::c_int;
    }

    let key = std::ffi::CString::new(name).ok()?;
    // Property values are at most 91 characters long, plus the terminator.
    let mut buffer = [0 as libc::c_char; 92];

    let length = unsafe { __system_property_get(key.as_ptr(), buffer.as_mut_ptr()) };
    if length <= 0 {
        return None;
    }

    Some(
        unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Display refresh rates to advertise to the server. The first entry is what the server paces
/// SteamVR at, so a single value keeps the video framerate unambiguous.
pub fn refresh_rates() -> Vec<f32> {
    #[cfg(target_os = "android")]
    {
        for property in REFRESH_RATE_OVERRIDE_PROPERTIES {
            if let Some(value) = system_property(property) {
                if let Some(rate) = refresh_rate_from_value(&value) {
                    info!(
                        "[HVR-DIAG] Huawei video framerate forced by {property}={value}: {rate}Hz (panel runs at {DEFAULT_REFRESH_RATE}Hz)."
                    );

                    return vec![rate];
                }
            }
        }
    }

    // Default to the physical 70 Hz panel; also advertise 90 Hz so the server can opt into it.
    vec![DEFAULT_REFRESH_RATE, 90.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_sane_refresh_rate() {
        assert_eq!(refresh_rate_from_value("35"), Some(35.0));
        assert_eq!(refresh_rate_from_value(" 72 "), Some(72.0));
        assert_eq!(refresh_rate_from_value("0"), None);
        assert_eq!(refresh_rate_from_value("fast"), None);
    }
}
