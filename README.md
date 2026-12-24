<div align="center">

**English** · [Castellano](README.es.md) · [Català](README.ca.md)

<img src="crates/cometa/assets/grafito/Icono.svg" width="72" height="72" alt="">

# Cometa

**An open-source drone ground station for Windows PCs, handhelds and Apple Silicon Macs.**

[**Windows x64**](https://github.com/josete734/cometa/releases/download/v2.2.0/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v2.2.0/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/manual/) · [Try it without a drone](#try-it-without-a-drone) · [Compatibility](#drone-compatibility)

</div>

![The cockpit in the simulator: flight actions on the left, camera on the right, live readings along the bottom and a minimap](docs/img/app/cockpit-en.webp)

Cometa shows the drone's video and telemetry (height, speed, battery, position) on one screen, records the flight and lets you review it afterwards. It works with a keyboard, a gamepad or a Legion Go, follows your system language (seven to choose from) and needs no account.

**New in 2.2.0.** On Windows, vision can use the graphics card: in **Vision › Live**, one button downloads Microsoft’s engine, tries it on your computer and deletes it if the card fails the trial. A model that cannot run on the card stays on the processor; **Models in use** says where each one runs. [Full release notes](CHANGELOG.md#220--2026-12-24).

## Try it without a drone

1. Install the [Windows build](https://github.com/josete734/cometa/releases/download/v2.2.0/Cometa-Setup-x64.exe), or on **Apple Silicon with macOS 14 or later** unzip the [Mac download](https://github.com/josete734/cometa/releases/download/v2.2.0/Cometa-macOS-arm64.zip) and drag `Cometa.app` to **Applications**. [Install guide](docs/en/install.md).
2. Open Cometa. In **Connection**, pick **Simulator** and press **Fly**. It works offline.
3. Fly with **WASD** and the arrow keys or a gamepad. **F8** switches to the full-screen viewer, **Esc** pauses and **F9** leaves the simulator.

## What you can do

- **Fly** with video, telemetry, photos and recording. [Controls and settings](docs/en/use.md).
- **Review flights.** Video, map, charts, events and photos share one clock. [Review and export](docs/flight-review.md).
- **Maps.** Explore, download for offline use, plan a route, compare two layers and look at the forest. [Maps guide](docs/mapas.md).
- **Vision.** Run ONNX models on your computer to spot wildlife, people or smoke. Experimental. [Vision guide](docs/vision.md) (Spanish).
- **Practise.** Follow me, Watch, Search and Practise by hand run in the simulator only. [Autopilot guide](docs/autopilot.md).
- **Ask, stream and share.** An assistant, voice, local RTMP streaming and a read-only web panel. [Streaming](docs/EMISION.md) · [Web panel](docs/PANEL-WEB.md) (Spanish).

![A flight open for review, with its track on the map, its readings and its charts at the same instant](docs/img/app/flight-en.webp)

To try the review, [download the sample log](docs/examples/oaks.csv?raw=true), open **Flights** and press **Open CSV…** Under **What is drawn** choose **Link** and find the spike at 3:14.

![Aerial image and topographic map of the same place, split by a draggable curtain](docs/img/app/compare-en.webp)

## Drone compatibility

Version 2.2.0 has not been flown. It has been tested on a Legion Go and on a Mac mini M1, with a simulated DJI Neo. The graphics card button has only been tried with AMD graphics. MAVLink, streaming and the USB bench have only been checked against simulated equipment. A physical gamepad and touch input are still untested. The hardware checks below were made with earlier versions.

| Hardware or link | What has been tested |
| --- | --- |
| **DJI Neo** (first generation) | On the ground with the real drone: pairing, Wi-Fi, video, telemetry, photos and recording. Airborne failsafes are not validated. |
| **Betaflight** (MSP), including compatible BETAFPV boards | [Read-only USB bench](docs/en/bench.md), with recorded data and a simulated controller. No flight control over MSP. |
| **MAVLink** (ArduPilot / PX4) and DroneBridge | Experimental UDP telemetry, control and mission upload. Flown in simulation with ArduCopter 4.7.3 and PX4 1.17 and 1.18. The geofence is not uploaded. Not validated in flight. |
| **ExpressLRS** (CRSF) | Experimental serial link. Bench-tested with props off on 2026-12-18 with a BetaFPV 1 W Micro TX over USB and a Meteor75 Pro P1 (link, telemetry, arming). Not validated in flight. |

Before connecting hardware, read the [compatibility guide](docs/COMPATIBILITY.md) and the [first-session checklist](docs/en/first-session.md).

## Documentation

- [Install and update](docs/en/install.md) · [Controls and settings](docs/en/use.md) · [FAQ](docs/FAQ.md) (Spanish) · [Website](https://josete734.github.io/cometa/)
- [Maps](docs/mapas.md) · [Autopilot](docs/autopilot.md) · [Field guide](docs/field-preview.md) · [Models](docs/MODELOS.md) · [Voice](docs/VOZ.md) · [Logs](docs/LOGS.md) · [ADS-B](docs/ADSB.md) · [ENAIRE](docs/ENAIRE.md)
- [Developer guides](docs/en/README.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## Build from source

Install Rust, Clang and the FFmpeg development libraries ([setup](CONTRIBUTING.md#set-up-and-check-a-change)), then run from the repository root:

```sh
cargo test --workspace --locked
cargo run --release --locked -p cometa -- --demo
```

On a Mac you can also [build the app](docs/macos.md#install-from-source).

[GPL-3.0-only](LICENSE) · [Third-party credits and model licences](THIRD-PARTY.md)

*The simulator uses PNOA imagery and MDT05 terrain. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) via [scne.es](https://www.scne.es/).*
