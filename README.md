<div align="center">

**English** · [Castellano](README.es.md) · [Català](README.ca.md)

<img src="crates/cometa/assets/grafito/Icono.svg" width="72" height="72" alt="">

# Cometa

**An open-source drone ground station for Windows PCs, handhelds and Apple Silicon Macs.**

[**Windows x64**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/manual/) · [Simulator](#try-it-without-a-drone) · [Compatibility](#drone-compatibility)

[What’s new in 1.13.4](CHANGELOG.md#1134--2026-12-21) · [Explore the flight deck](https://josete734.github.io/cometa/#flight-deck)

</div>

![Cometa in the simulator, with flight controls on the left, live instruments below and camera controls on the right](site/grafito/cabina-en.webp)

*The flight deck in the offline simulator. Cometa follows your system language.*

Fly through the oak grove in the simulator, [inspect a sample flight at 03:14](#read-the-flight-log) and compare the terrain with the aerial image. All three examples work without a drone.

### New in 1.13.4

**Meteor practice.** F9 → F7 → Manual ELRS uses your transmitter settings and progressive throttle. Center holds throttle. Holding LB + RB for 0.3 s on a live ELRS link requests disarm, which causes a fall in the air. Check the FC report. Flight testing is pending.

**Connections and manual throttle.** F1 opens a choice of four links. On BETAFPV, “Start climb” unlocks manual throttle at minimum. Centering the stick holds the throttle setting. The pilot controls altitude. Notifications no longer move the menus.

### New in 1.13.2

**BETAFPV and RF-DETR.** The bench filters stale MSP readings. CRSF control requires fresh link data. If live detection slows down repeatedly, Cometa retries DirectML before switching to CPU.

### New in 1.13.1

**Grafito 2.** Flight notices sit clear of the telemetry strip. The return button explains when it is unavailable. Select a model to compare examples before downloading it, or open the practice map to edit the search area with the sidebar out of the way.

### New in 1.12.0

**Smoke alerts.** A question mark flags unconfirmed smoke. A plus sign marks a persistent track. Overlapping boxes on the same plume share a vote. On the included video, three model runs on a Legion Go produced no false smoke alerts after tuning. This test does not measure accuracy in flight. [Vision test and limitations](docs/vision.md#ensayo-local-con-el-vídeo-incluido) (Spanish).

### New in 1.11.1

**RF-DETR Medium runs on DirectML.** The Model store re-exports RF-DETR Medium with `rfdetr` 1.13.3 (opset 17, same classes and `[1,300,6]` output): on a Legion Go (Radeon 780M) it goes from failing DirectML and falling back to CPU (~1.7 fps on two threads) to ~6.9 fps on DirectML (~145 ms per 640×640 image), with the same detections. MegaDetector V6 MIT is unchanged; the new conversion comes from `models-2026.12.2`. [1.11.1 notes](CHANGELOG.md#1111--2026-12-19) · [Export recipe](docs/model-exports.md) (Spanish).

### New in 1.3

**Zoom around a point.** Pinch in Missions or Map Studio. The map stays anchored at the pointer on a trackpad and between your fingers on a touchscreen. [Watch the gesture](docs/img/grafito/map-zoom.gif).

**Pick a model for your footage.** The [model store](docs/vision.md) offers 21 weights across 11 downloadable families, including MegaDetector V6 MIT, RF-DETR Medium, smoke detection, wildlife and European birds. The original BAMBI experiment requires a local file. Verify downloaded variants before going offline, including inactive ones. [Watch the bird classifier](docs/img/grafito/model-store.gif).

[![Cometa’s model store showing a download size or a choice of variants for each model](site/grafito/vision-en.webp)](docs/vision.md)

## Try it without a drone

1. Run the [Windows installer](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) and launch Cometa from Start. For a portable copy, [extract the full ZIP](docs/en/install.md). The separate `cometa.exe` is for the updater. If the Neo disappears after that exe-only update, install the full Setup or extract the full ZIP.

   On **Apple Silicon with macOS 14 or later**, unzip the [Mac download](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip), drag `Cometa.app` to **Applications** or `~/Applications` and open it there. The app is signed with Developer ID and notarized by Apple. You don’t need Rust or Homebrew.

2. Choose **Fly in simulator** on the home screen or run `.\cometa.exe --demo` in PowerShell. The simulator starts in a hover and works offline.
3. Use **WASD** and the **arrow keys**, a gamepad or the built-in controls on a Legion Go. **F8** switches views, **Esc** pauses and **F9** exits the demo.

![Viewer with the heading, altitude, speed, minimap and Exit demo button over the simulated terrain](site/grafito/visor-en.webp)

The **cockpit** puts live video and telemetry on the same screen. On supported inputs, [dual recording](docs/field-preview.md#set-up-the-hud-and-record) saves a clean MP4 and a second copy with flight instruments. **F5** lets you map a gamepad or a radio in USB joystick mode.

**Vision** is an experimental tool that runs ONNX models on your device. Download a model from **F2 → Model store** to detect wildlife or outline tree crowns in an aerial photo. The [field guide](docs/field-preview.md#tell-a-guide-from-a-detection) explains how to distinguish a demo annotation from a model prediction.

**Local rehearsal · since 1.5.0** · Try Follow me, Watch or Scan in the assisted simulator. Prepare in F10, confirm in the viewer, then press Space to take control. Review the event in F4 before leaving with F9. These exercises are local and do not control connected aircraft. [Simulator guide](docs/en/use.md#autopilot-example).

**Opt-in weather and HDMI capture v2 · since 1.5.0** · Under **F7 → Safety → Weather**, enable Open-Meteo wind and visibility using your rounded position (~1 km). It is off by default, uses separate ICON-EU wind and ECMWF IFS sky models, warns at 5/6 m/s and marks the Neo limit at 8 m/s; a second switch can block takeoff with fresh data at the limit. HDMI capture now shows its phase and negotiated format, rejects 4K, caps recording at 30 fps, keeps the MP4 open across a short signal gap with a `gap` row in the timeline, warns below 1.9 GB free and still closes within 2 s.

**ENAIRE UAS zones and location · since 1.5.0** · Under **F7 → UAS zones**, show the cached ENAIRE geographical layers and check your position. The check is indicative: Cometa is not the official viewer. Both maps add **My location**, preferring the GNSS receiver, then Windows location, then an approximate IP fallback. **Shift+E** still rehearses a dummy stream and does not open a socket. A consented publish, documented separately, stays on `127.0.0.1`. [Try the rehearsal](docs/en/use.md#try-the-simulator).

**Local web panel · since 1.7.0 · gallery since 1.8.0** · Under **F7 → System → Local web panel**, enable the panel and open it in a browser. It is off by default and read-only; 1.8.0 adds a gallery of videos, photos and sightings, a compare picker and a live cabin card; for a phone choose **Local network** or **Tailscale** and pair with the QR. [Web panel guide](docs/PANEL-WEB.md) (Spanish).

**Cometapp Cloud · optional** · Under **F7 → System → Cloud panel**, link this computer with a Google or GitHub account and sync a private read-only copy to `app.cometapp.org`. Includes history, routes, charts, gallery, downloads and live cabin; choose whether to upload MP4 videos, photos and sightings, sync manually or automatically, and unlink anytime. The local copy and local panel are untouched. [Cloud guide](docs/COMETAPP-CLOUD.md) (Spanish).

## Read the flight log

[Review a recording in Cometa 1.13.4](docs/flight-review.md). Jump to a gap in the timeline, compare video with sensor readings and export subtitles or a JSON summary without coordinates.

[Download the sample log](docs/examples/oaks.csv?raw=true) and open it in **F4 → History → Open CSV…**. In **Charts**, find the spike at **3:14**. The last telemetry update was 74 ms old. At that point the simulated drone was 26.8 m up with 74% battery left.

![Four minutes and 32 seconds of simulated telemetry showing altitude, battery and a spike in link age just before 200 seconds](site/grafito/charts-en.webp)

Click a graph and choose **View table** to inspect the nearest sample. **Player** uses the same cursor for available recordings and shows when no clip covers that instant. The sample has no video. Press **Play** in **Player** to follow the route alongside its readings.

**F4 → History** shows each saved GPS track alongside its photos. The mission player can show video alongside matching telemetry. Export a PDF report or open the track in another mapping tool as GeoJSON.

### Compare the landscape

Press **Shift+M** to open Map Studio. Choose **Explore → El Encinar · Simulator**, then **Compare**. Select the orthophoto on one side and relief on the other. Drag the divider across the route. Both layers for the example area are included. For other areas, [prepare your offline maps](docs/field-preview.md#review-a-mission-offline) while connected.

![Aerial imagery beside terrain contours, with the same route and playback time](site/grafito/map-compare-en.webp)

## Drone compatibility

| Hardware or link | What has been tested |
| --- | --- |
| **DJI Neo** (first generation) | Ground tests with real hardware covered pairing, Wi-Fi, video, telemetry, photos and recording. Airborne failsafes remain unvalidated. |
| **Betaflight** (MSP), including compatible BETAFPV boards | [Read-only USB bench](docs/en/bench.md) tested with recorded data and a simulated controller. No flight control over MSP. |
| **MAVLink** (ArduPilot / PX4) and **DroneBridge** | Experimental UDP telemetry and mission upload. Leaving SAFE needs a DroneBridge (`udpout:<ip>:14550`) or SITL profile, live vehicle telemetry, a whitelist and 0.25 s of neutral sticks. Not validated in flight. The geofence upload is not in 1.13.4. |
| **ExpressLRS** (CRSF) | Experimental serial link. Bench-tested with props off on 2026-12-18 with a BetaFPV 1 W Micro TX over USB and a Meteor75 Pro P1 (link, telemetry, arming); not validated in flight. |

Before connecting hardware, check the [compatibility guide](docs/COMPATIBILITY.md) and [first-session checklist](docs/en/first-session.md).

The interface was checked in the simulator. Physical testing with controllers, touch input and Legion Go is still pending for this release.

<details>
<summary><strong>A small spoiler from the workshop</strong></summary>

We’re developing our own hardware for Cometa, too.

</details>

## Documentation

- [Install and update](docs/en/install.md) · [Controls and settings](docs/en/use.md) · [Field guide](docs/field-preview.md) · [Website](https://josete734.github.io/cometa/)
- [Logs](docs/LOGS.md) · [Models](docs/MODELOS.md) · [ADS-B](docs/ADSB.md) · [ENAIRE](docs/ENAIRE.md) · [Broadcast](docs/EMISION.md) · [Voice](docs/VOZ.md)
- [Developer guides](docs/en/README.md#development) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

Since [1.0.1](CHANGELOG.md#101--2026-12-14), Cometa follows your system language. Choose one of seven languages in **F7 → System → Language** or select **System** to switch back.

<details>
<summary><strong>Build from source</strong></summary>

Install stable Rust, Clang and the FFmpeg development libraries. Follow the [platform setup](CONTRIBUTING.md#set-up-and-check-a-change) and run these commands from the repository root.

```sh
cargo test --workspace --locked
cargo run --release --locked -p cometa -- --demo
```

The Windows and Mac downloads include FFmpeg and ONNX Runtime for CPU. See the [Mac guide](docs/macos.md) for manual updates and [building from source](docs/macos.md#install-from-source).

</details>

[GPL-3.0-only](LICENSE) · [Model licenses and third-party credits](THIRD-PARTY.md)

*Simulated route and log. The map and simulator use PNOA imagery. The contour lines and simulator terrain come from MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) via [scne.es](https://www.scne.es/).*
