# Drone compatibility

[English README](../README.md) · [Castellano](DRIVERS.md#estado-de-un-vistazo)

Cometa uses separate drivers for different flight controllers and links. The tables describe the current Windows release. Hardware, firmware and the selected connection all affect which features are available.

## Compatible and hardware-tested

| Aircraft | Connection | Checked with hardware |
|---|---|---|
| **DJI Neo (first generation)** | Bluetooth pairing with Wi-Fi and UDP for the session | Ground checks cover the connection, live HEVC video, telemetry, photos and recording. Cometa's airborne failsafes still need validation. |

Validation covers the first-generation model and the functions listed above. See the [preflight and safety guide](en/first-session.md) for test limits.

## Compatibility in development

| Ecosystem | Intended link | State |
|---|---|---|
| **Betaflight FPV**, including BETAFPV models running Betaflight | MSP over serial USB | The core driver has automated tests against a simulated flight controller. The app shows it as “En desarrollo” and offers no MSP connection yet. |
| **MAVLink**, targeting ArduPilot and PX4 | UDP | The core driver has automated tests against a simulated vehicle. The app shows it as “En desarrollo” and offers no MAVLink connection yet. |

BETAFPV is a manufacturer and Betaflight is flight-controller firmware. The [BETAFPV Air65 Racing firmware page](https://support.betafpv.com/hc/en-us/articles/32980449219865-CLI-and-Firmware-for-Air65-Racing) is one example of a model using Betaflight. Cometa has yet to validate this aircraft or other individual Betaflight models.

## Experimental links and video inputs

The [field guide](field-preview.md#two-independent-connections) describes a dedicated **Meteor75 Pro P1** profile for the P1 HD VRX Standard, an HDMI capture device and an independent CRSF radio interface. The **Equipment** picker and **Lab** check device names, telemetry, controller input and frame timing separately. The full chain is awaiting bench tests. The Micro TX USB port alone is not a verified control interface. The following table distinguishes preview features from the current release.

| Input | What's available |
|---|---|
| **ExpressLRS / CRSF** | Simulated serial module tests only. Since 0.8.0, the radio always starts in safe mode. Changing control state requires explicit confirmation. There is no automatic takeoff, landing or RTH. |
| **External UVC capture** | Sources exposed by the operating system can feed the HUD, Vision and photos. Since 0.8.0, dual MP4 recording uses the displayed frames. Individual adapters and end-to-end delay remain unverified. |
| **Demo mode** | Use `cometa.exe --demo` without an aircraft. F9 starts or stops the field demo; the home screen also offers **Fly in simulator**. |

[Driver internals in Spanish](DRIVERS.md) · [Simulated tests](SITL.md) · [Installation](en/install.md)
