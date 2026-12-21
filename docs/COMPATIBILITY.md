# Drone compatibility

[English README](../README.md) · [Castellano](DRIVERS.md#estado-de-un-vistazo)

Cometa uses separate drivers for different flight controllers and links. Hardware, firmware and the selected connection affect which features are available. See the [Mac guide](macos.md#check-the-connection-on-the-ground) for the checks still pending on macOS.

The hardware checks below describe previous ground tests. Cometa 1.13.2 includes simulator exercises for Autopilot and a dummy broadcast rehearsal. Those exercises do not control an aircraft or open a socket. A consented RTMP publish, if you arm it, stays on `127.0.0.1` and is not cleared for flight. This version still needs hardware checks with a physical gamepad and the Legion Go touchscreen, including two-finger map zoom.

## Compatible and hardware-tested

| Aircraft | Connection | Checked with hardware |
|---|---|---|
| **DJI Neo (first generation)** | Bluetooth pairing with Wi-Fi and UDP for the session | Ground checks cover the connection, live HEVC video, telemetry, photos and recording. Cometa's airborne failsafes still need validation. |

Validation covers the first-generation model and the functions listed above. See the [preflight and safety guide](en/first-session.md) for test limits. A DJI **RC-N3** controller paired to the Neo takes over the aircraft link; Cometa connects to the drone over Bluetooth and its own Wi-Fi access point, so it cannot see a Neo linked to the RC-N3. Disconnect the RC-N3 and power-cycle the drone before connecting with Cometa.

## Compatibility in development

| Ecosystem | Intended link | State |
|---|---|---|
| **Betaflight FPV**, including BETAFPV models running Betaflight | MSP over serial USB | **F1 → Betaflight** opens the [read-only USB bench](en/bench.md). The flight driver is tested in simulation only. |
| **MAVLink**, targeting ArduPilot and PX4, including a DroneBridge profile | UDP | **F1 → MAVLink** offers experimental telemetry and mission upload. Leaving SAFE needs a DroneBridge preset (`udpout:<ip>:14550`) or SITL, live vehicle telemetry, the outbound whitelist and 0.25 s of neutral sticks. A lost link returns to SAFE. Tests use a simulated vehicle. The geofence upload is not in 1.13.2. Not validated in flight. |

BETAFPV is a manufacturer and Betaflight is flight-controller firmware. The [BETAFPV Air65 Racing firmware page](https://support.betafpv.com/hc/en-us/articles/32980449219865-CLI-and-Firmware-for-Air65-Racing) is one example of a model using Betaflight. Cometa has yet to validate this aircraft or other individual Betaflight models.

## Experimental links and video inputs

The [field guide](field-preview.md#two-independent-connections) describes a dedicated **Meteor75 Pro P1** profile for the P1 HD VRX Standard, an HDMI capture device and an independent CRSF radio interface. The **Equipment** picker and **Lab** check device names, telemetry, controller input and frame timing separately. The radio chain (Micro TX 1 W over Direct USB, ExpressLRS 4.x, Meteor75 Pro P1) was bench-tested with props off on 2026-12-18; the full chain is not validated in flight. The following table distinguishes preview features from the current release.

| Input | What's available |
|---|---|
| **ExpressLRS / CRSF** | Bench-tested with props off on 2026-12-18 (link, telemetry, arming); not validated in flight. Since 0.8.0, the radio always starts in safe mode. Changing control state requires explicit confirmation. There is no automatic takeoff, landing or RTH. |
| **External UVC capture** | Sources exposed by the operating system can feed the HUD, Vision and photos. Since 0.8.0, dual MP4 recording uses the displayed frames. Individual adapters and end-to-end delay remain unverified. |
| **Demo mode** | Choose **Fly in simulator** on the home screen without an aircraft. Press **F9** to exit. |

[Driver internals in Spanish](DRIVERS.md) · [Simulated tests](SITL.md) · [Installation](en/install.md)
