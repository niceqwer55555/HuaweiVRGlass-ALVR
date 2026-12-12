#include "ALVR-common/packet_types.h"
#include "Logger.h"
#include "bindings.h"
#include <cmath>
#include <memory>
#include <mutex>

#ifndef __APPLE__
// Workaround symbol clash in openvr.h / openvr_driver.h
namespace alvr_chaperone {
#include <openvr.h>
}
using namespace alvr_chaperone;
#endif

std::mutex chaperone_mutex;

bool isOpenvrInit = false;

void InitOpenvrClient() {
    Debug("InitOpenvrClient");

#ifndef __APPLE__
    std::unique_lock<std::mutex> lock(chaperone_mutex);

    if (isOpenvrInit) {
        return;
    }

    vr::EVRInitError error;
    // Background needed for VRCompositor()->GetTrackingSpace()
    vr::VR_Init(&error, vr::VRApplication_Background);

    if (error != vr::VRInitError_None) {
        Warn("Failed to init OpenVR client! Error: %d", error);
        return;
    }
    isOpenvrInit = true;
#endif
}

void ShutdownOpenvrClient() {
    Debug("ShutdownOpenvrClient");

#ifndef __APPLE__
    std::unique_lock<std::mutex> lock(chaperone_mutex);

    if (!isOpenvrInit) {
        return;
    }

    isOpenvrInit = false;
    vr::VR_Shutdown();
#endif
}

bool IsOpenvrClientReady() { return isOpenvrInit; }

// Reads the SteamVR room boundary (the chaperone walls drawn in Room Setup) as floor line
// segments. Each output point is an (x, z) pair in meters, relative to the standing tracking space
// origin; consecutive pairs form one segment.
extern "C" unsigned int GetChaperoneBounds(float* outPoints, unsigned int maxPoints) {
#ifndef __APPLE__
    if (outPoints == nullptr || maxPoints < 2) {
        return 0;
    }

    std::unique_lock<std::mutex> lock(chaperone_mutex);
    if (!isOpenvrInit) {
        return 0;
    }

    auto setup = vr::VRChaperoneSetup();
    if (setup == nullptr) {
        return 0;
    }

    vr::HmdQuad_t quads[64];
    uint32_t quadCount = 64;
    // Live data is what the user currently sees; fall back to the working copy if unavailable.
    bool ok = setup->GetLiveCollisionBoundsInfo(quads, &quadCount);
    if (!ok || quadCount == 0) {
        quadCount = 64;
        ok = setup->GetWorkingCollisionBoundsInfo(quads, &quadCount);
    }

    unsigned int count = 0;
    auto push = [&](float x, float z) {
        if (count + 2 > maxPoints) {
            return;
        }
        outPoints[count] = x;
        outPoints[count + 1] = z;
        count += 2;
    };

    if (ok) {
        for (uint32_t q = 0; q < quadCount && count + 8 <= maxPoints; q++) {
            // Project the quad onto the floor. Upright wall quads collapse to a single segment,
            // while quads already lying on the floor keep their four edges.
            float px[4];
            float pz[4];
            int n = 0;
            for (int c = 0; c < 4; c++) {
                const float x = quads[q].vCorners[c].v[0];
                const float z = quads[q].vCorners[c].v[2];
                bool duplicate = false;
                for (int i = 0; i < n; i++) {
                    if (std::fabs(px[i] - x) < 0.001f && std::fabs(pz[i] - z) < 0.001f) {
                        duplicate = true;
                        break;
                    }
                }
                if (!duplicate) {
                    px[n] = x;
                    pz[n] = z;
                    n++;
                }
            }

            if (n < 2) {
                continue;
            }

            for (int i = 0; i < n; i++) {
                const int j = (i + 1) % n;
                push(px[i], pz[i]);
                push(px[j], pz[j]);
            }
        }
    }

    if (count == 0) {
        // No room setup: fall back to the rectangular play area.
        auto chaperone = vr::VRChaperone();
        vr::HmdQuad_t rect;
        if (chaperone != nullptr && chaperone->GetPlayAreaRect(&rect)) {
            for (int i = 0; i < 4; i++) {
                const int j = (i + 1) % 4;
                push(rect.vCorners[i].v[0], rect.vCorners[i].v[2]);
                push(rect.vCorners[j].v[0], rect.vCorners[j].v[2]);
            }
        }
    }

    return count;
#else
    return 0;
#endif
}

// Returns the tracking universe (seated/standing) currently selected in SteamVR. This lets the
// server pick the matching 3DoF eye height: seated -> ~1.2 m, standing -> ~1.6 m.
// 0 = TrackingUniverseSeated, 1 = TrackingUniverseStanding, -1 = unavailable.
extern "C" int GetAlvrTrackingSpace() {
#ifndef __APPLE__
    if (!isOpenvrInit) {
        return -1;
    }
    auto compositor = vr::VRCompositor();
    if (compositor == nullptr) {
        return -1;
    }
    return compositor->GetTrackingSpace() == vr::TrackingUniverseStanding ? 1 : 0;
#else
    return -1;
#endif
}

void _SetChaperoneArea(float areaWidth, float areaHeight) {
    Debug("SetChaperoneArea");

#ifndef __APPLE__
    std::unique_lock<std::mutex> lock(chaperone_mutex);

    const vr::HmdMatrix34_t MATRIX_IDENTITY
        = { { { 1.0, 0.0, 0.0, 0.0 }, { 0.0, 1.0, 0.0, 0.0 }, { 0.0, 0.0, 1.0, 0.0 } } };

    float perimeterPoints[4][2];

    perimeterPoints[0][0] = -1.0f * areaWidth;
    perimeterPoints[0][1] = -1.0f * areaHeight;
    perimeterPoints[1][0] = -1.0f * areaWidth;
    perimeterPoints[1][1] = 1.0f * areaHeight;
    perimeterPoints[2][0] = 1.0f * areaWidth;
    perimeterPoints[2][1] = 1.0f * areaHeight;
    perimeterPoints[3][0] = 1.0f * areaWidth;
    perimeterPoints[3][1] = -1.0f * areaHeight;

    auto setup = vr::VRChaperoneSetup();

    if (setup != nullptr) {
        vr::VRChaperoneSetup()->SetWorkingPerimeter(
            reinterpret_cast<vr::HmdVector2_t*>(perimeterPoints), 4
        );
        vr::VRChaperoneSetup()->SetWorkingStandingZeroPoseToRawTrackingPose(&MATRIX_IDENTITY);
        vr::VRChaperoneSetup()->SetWorkingSeatedZeroPoseToRawTrackingPose(&MATRIX_IDENTITY);
        vr::VRChaperoneSetup()->SetWorkingPlayAreaSize(areaWidth, areaHeight);
        vr::VRChaperoneSetup()->CommitWorkingCopy(vr::EChaperoneConfigFile_Live);
    }

    auto settings = vr::VRSettings();

    if (settings != nullptr) {
        // Hide SteamVR Chaperone
        vr::VRSettings()->SetFloat(
            vr::k_pch_CollisionBounds_Section, vr::k_pch_CollisionBounds_FadeDistance_Float, 0.0f
        );
    }

#endif
}

#ifdef __linux__
std::unique_ptr<vr::HmdMatrix34_t> GetInvZeroPose() {
    Debug("GetInvZeroPose");

    std::unique_lock<std::mutex> lock(chaperone_mutex);
    if (!isOpenvrInit) {
        return nullptr;
    }
    auto mat = std::make_unique<vr::HmdMatrix34_t>();
    // revert pulls live into working copy
    vr::VRChaperoneSetup()->RevertWorkingCopy();
    auto compositor = vr::VRCompositor();
    if (compositor == nullptr) {
        return nullptr;
    }
    if (compositor->GetTrackingSpace() == vr::TrackingUniverseStanding) {
        vr::VRChaperoneSetup()->GetWorkingStandingZeroPoseToRawTrackingPose(mat.get());
    } else {
        vr::VRChaperoneSetup()->GetWorkingSeatedZeroPoseToRawTrackingPose(mat.get());
    }
    return mat;
}
#endif
