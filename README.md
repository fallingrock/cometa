<div align="center">

**English** · [Castellano](README.es.md) · [Català](README.ca.md)

![Cometa](docs/img/readme/cometa.svg)

**An open-source drone ground station for Windows PCs, handhelds and Apple Silicon Macs.**

[**Windows x64**](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/manual/) · [Simulator](#try-it-without-a-drone) · [Compatibility](#drone-compatibility)

[Cometa 1.1.1 · Release notes](https://github.com/josete734/cometa/releases/tag/v1.1.1) · [Watch the 24-second demo](https://josete734.github.io/cometa/#flight-deck)

</div>

![Map Studio showing a 13-waypoint route over an oak grove, with the mission planner open](docs/img/readme/map-studio-en.webp)

*Route from the simulated log over PNOA aerial imagery · IGN / CNIG · CC BY 4.0 scne.es*

In this example, 13 waypoints trace a route through an oak grove north of Madrid. You can fly over the same terrain in the simulator and [open the simulated flight log](#read-the-flight-log) for this route.

Open **Map Studio** with **Shift+M**. Save maps for offline use, compare two layers with a slider and check the elevation profile before exporting GPX or KML. In Spain you can download 4K orthophotos or stitch four tiles into an 8K image.

## Try it without a drone

1. Run the [Windows installer](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) and launch Cometa from Start. For a portable copy, [extract the full ZIP](docs/en/install.md). The separate `cometa.exe` is for the updater.

   On **Apple Silicon with macOS 14 or later**, unzip the [Mac download](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip), drag `Cometa.app` to **Applications** or `~/Applications` and open it there. The app is signed with Developer ID and notarized by Apple. You don’t need Rust or Homebrew.

2. Choose **Fly in simulator** on the home screen or run `.\cometa.exe --demo` in PowerShell. The simulator starts in a hover and works offline.
3. Use **WASD** and the **arrow keys**, a gamepad or the built-in controls on a Legion Go. **F8** switches views, **Esc** pauses and **F9** exits the demo.

![Cometa simulator above the dirt track between the oaks, with heading, altitude, speed and battery in view](docs/img/readme/simulator-en.webp)

The **cockpit** puts live video and telemetry on the same screen. On supported inputs, [dual recording](docs/field-preview.md#set-up-the-hud-and-record) saves a clean MP4 and a second copy with flight instruments. **F5** lets you map a gamepad or a radio in USB joystick mode.

**Vision** is an experimental tool that runs ONNX models on your device. Download a model from **F2 → Model store** to detect wildlife or outline tree crowns in an aerial photo. The [field guide](docs/field-preview.md#tell-a-guide-from-a-detection) explains how to distinguish a demo annotation from a model prediction.

## Read the flight log

[Review a recording in Cometa 1.1.1](docs/flight-review.md). Jump to a gap in the timeline, compare video with sensor readings and export subtitles or a JSON summary without coordinates.

[Download the sample log](docs/examples/oaks.csv?raw=true) and open it in **F4 → Charts → Open CSV**. Find the spike at **3:14**. The last telemetry update was 74 ms old. At that point the simulated drone was 26.8 m up with 74% battery left.

![Four minutes and 32 seconds of simulated telemetry showing altitude, battery and a spike in link age just before 200 seconds](docs/img/readme/charts-en.webp)

Click any graph to set the playback time. **Player** uses the same cursor for available recordings and shows when no clip covers that instant. The sample has no video. Press **Play** to follow the three traces alongside the readings at each instant.

**F4 → History** shows each saved GPS track alongside its photos. The mission player can show video alongside matching telemetry. Export a PDF report or open the track in another mapping tool as GeoJSON.

## Drone compatibility

| Hardware or link | What has been tested |
| --- | --- |
| **DJI Neo** (first generation) | Ground tests with real hardware covered pairing, Wi-Fi, video, telemetry, photos and recording. Airborne failsafes remain unvalidated. |
| **Betaflight** (MSP) | [Read-only USB bench](docs/en/bench.md) tested with recorded data and a simulated controller. No flight control over MSP. |
| **MAVLink** (ArduPilot / PX4) | Experimental UDP telemetry and mission transfer with a simulated vehicle. Cometa disables manual piloting over this link. |
| **ExpressLRS** (CRSF) | Experimental serial link tested with a simulated module. Hardware validation is pending. |

Before connecting hardware, check the [compatibility guide](docs/COMPATIBILITY.md) and [first-session checklist](docs/en/first-session.md).

<details>
<summary><strong>A small spoiler from the workshop</strong></summary>

We’re developing our own hardware for Cometa, too.

</details>

## Documentation

- [Install and update](docs/en/install.md) · [Controls and settings](docs/en/use.md) · [Field guide](docs/field-preview.md) · [Website](https://josete734.github.io/cometa/)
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

*Simulated route and log. The map and simulator use PNOA imagery. The banner contours and simulator terrain come from MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) via [scne.es](https://www.scne.es/).*
