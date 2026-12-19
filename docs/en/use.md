# Using Cometa

[Documentation](README.md) · [Castellano](../uso.md)

Cometa follows your system language at startup and uses English if that language is unavailable. To save a different language, open **F7 → System → Language** or use the selector at the bottom of the **M** menu. Choose **System** to follow your device again.

This guide covers Cometa 1.11.1. The startup and settings screenshots show the Spanish interface. The [field guide](../field-preview.md) covers the viewer and cockpit views, the model store, offline maps and the minimap. See also [logs](../LOGS.md), [models](../MODELOS.md), [ADS-B](../ADSB.md), [ENAIRE](../ENAIRE.md), [broadcast](../EMISION.md) and the [local web panel](../PANEL-WEB.md).

## Flight deck

**Connect drone** starts the Bluetooth and Wi-Fi connection. Choose **Other links** (F1) for manual setup, serial links and the status of each integration. **HUD**, beside Autopilot, opens **Settings → Video** scrolled to the editor. **F8** still switches Viewer and Cockpit. A DJI **RC-N3** linked to the Neo hides the aircraft from Bluetooth and from the drone’s Wi-Fi: unlink the controller and power-cycle the aircraft. Managed Wi-Fi validates the associated SSID and BSSID against the paired credentials before trusting a 192.168.2.x address; if the stored MAC is missing, pair again over BLE. Check [drone compatibility](../COMPATIBILITY.md) before choosing a connection.

![Cometa at startup with the two connection options and no telemetry](../img/grafito/inicio.webp)

Select the source to inspect the connection or the clock to open the log. **Autopilot** opens an offline exercise and shows observation status when equipment is connected. The right side shows telemetry age, battery and the menu. Select the Cometa name to leave the simulator. With an active link the same control opens Connection and keeps the link open.

The **Flight** and **Camera** rails flank the camera feed. Flight mode is on the left. The rail adapts to the available height: it shrinks buttons and hides weather in small windows, with no scrolling or covered controls. The control source is shown on the ground only (it is locked in flight), and the two landing buttons appear in flight, pinned to the bottom. Flight alerts remain visible above the menu.

**Blocky or frozen video.** A console message such as `Could not find ref with POC` means the HEVC decoder is missing a reference picture. Cometa requests a new keyframe and skips damaged pictures while recovering. Wait for a stable, moving feed before takeoff. Press **K** to request another keyframe. If the problem recurs, use **F3 → Enviar** (or **Copy** / **Save**): all three share the same redacted package (summary plus technical log in English). **Enviar** shows a preview first and opens a GitHub issue that you submit yourself.

The bottom strip pairs each reading with its unit and shows a dash for missing values. **GPS · HOME** indicates that the home point is set. The example uses simulated telemetry, IGN aerial imagery and a 3D terrain model.

![Simulated camera feed, heading, artificial horizon and telemetry](../../site/grafito/cabina-en.webp)

| Key | Panel or action |
|---|---|
| **M** | Open or close the menu |
| **F1** | **Connection** |
| **F2** | Local detection (**Vision**) and the **Model store** |
| **F3** | Events and errors (**Log**) |
| **F4** | **Missions** · History, Map, Player and Charts |
| **Shift+M** | Open or close Map Studio |
| **F5** | Controller status and input (**Controller**) |
| **F6** | **Assistant** |
| **F7** | **Settings** |
| **H** | Toggle heading tape and artificial horizon; in F8, also the minimap and the other indicators |
| **P** / **R** | Photo / start or stop recording when supported |
| **F8** | Switch between the Viewer and the Cockpit; the viewer shows video with a configurable HUD and minimap |
| **F9** | Start or end the offline field demo |
| **F10** | Open Autopilot |
| **Shift+E** | Open the local streaming rehearsal |
| **F11** | Toggle fullscreen |

For connection controls, gamepad mappings and flight commands, see the [detailed controls reference](../uso.md) and [safety guide](first-session.md).

![Viewer with flight instruments over the simulator](../../site/grafito/visor-en.webp)

## Find a setting

Open **Settings** (F7). Type one or more words to search all categories, in any order and with or without accents. For example, `version diagnostics` finds **About**. Select **Clear** to clear the search or choose a category to go there directly.

| Category | Controls |
|---|---|
| **Flight** | Profiles, stick response, mode and axis inversion |
| **Safety** | Battery, geofence, GPS, video-only mode, opt-in weather, pilot position and the drone's last position |
| **UAS zones** | Official ENAIRE layers on the map and position check |
| **Video** | HUD, recording, CSV telemetry and the demo video source in demo mode |
| **Practice** | Simulator, controls and graphics quality |
| **Links** | ELRS serial link and HDMI capture |
| **Shortcuts** | Keyboard, D-pad and session actions |
| **Autopilot** | Simulated mission, voice and language, tracking, memory and limits |
| **Broadcast** | Local RTMP and RTMPS rehearsal |
| **System** | Updates, version, diagnostics, release notes and licenses |

![Settings showing flight profiles and stick response controls](../img/grafito/ajustes.webp)

The **Links** page scans for serial ports and capture devices in the background. Choose the module’s port if more than one appears. Select **Scan** after plugging in a device to refresh the list. In an ELRS session, the flight deck displays the fixed control state and offers a shortcut to external video. See the [limits of experimental links](../COMPATIBILITY.md#experimental-links-and-video-inputs).

**Weather** (also under **Safety**) is off by default. When enabled, Cometa queries Open-Meteo with your position rounded to two decimals (~1 km) in two separate requests: `icon_eu` for wind at 10/80/120 m, direction and gust at 10 m, and `ecmwf_ifs` for visibility and sky. It never uses `best_match` or a fallback model outside the ICON-EU domain. The last result is cached in `weather.json`; fresh (<15 min), stale (15–60 min), expired (>60 min) and no-data states are shown, with two compact lines in the flight rail. Neo warns at 5 m/s mean or 6 m/s gust and marks the limit at 8 m/s; a second switch, also off by default, blocks takeoff only with fresh data at the limit. Battery, link and GPS keep precedence. Weather is informative and never a flight order. The demo uses the simulator wind without network. Attribution: *Weather data by Open-Meteo.com*. The 8 m/s limit applies to sustained mean wind on Neo; an 8 m/s gust without a mean ≥ 8 m/s remains a warning. Open-Meteo free use is non-commercial (CC BY 4.0 data; AGPL-3 server). For commercial use, save your key in `weather.key` inside the data folder with private permissions; Cometa never displays it or includes it in settings, diagnostics, errors or logs.


**Controller** (F5) shows the current stick assignments and an explicit **Controller / Keyboard** source selector. It only changes on the ground, in SAFE and after 0.25 s neutral. With Keyboard selected, controller Y/B/View do not take off or land. The assignments for Mode 1 depend on the active link. Use **Shortcuts** for keyboard and D-pad controls.

**DJI Neo with a keyboard.** Choose **Keyboard** as the control source in **Controller (F5)** or the cockpit (only on the ground, in SAFE and after 0.25 s neutral). A connected idle controller no longer inhibits WASD/arrow keys; with **Controller** selected the keyboard is ignored. Release the flight keys and press **T** in the active window. Review the preflight message and confirm on screen or cancel with **Esc**. Pressing **T** alone cannot launch the Neo with keyboard controls. Losing window focus cancels the dialog. If a controller connects or disconnects before you confirm, restart the preflight check; with Keyboard selected, the controller does not count as the source. Without a confirmed home point and reliable positioning, do not rely on automatic return or the distance geofence. This workflow has been tested with simulated telemetry only.

With several controllers connected, choose the one that flies with **USE THIS ONE**; the new one waits for centered sticks before it takes over. To fly with a gamepad Cometa does not recognise, or with an EdgeTX or Radiomaster radio in USB joystick mode, press **SET UP**. The wizard asks you to move both sticks to their limits, push each stick in the direction it names and press the button or flip the switch for each action, then saves the mapping for that controller in `mandos.json`. A radio throttle without a spring holds altitude at mid-travel; after the radio connects, Cometa does not know where that throttle sits until it moves, so until then it acts as if no controller were connected. **DELETE PROFILE** returns to the standard mapping. Neither the mapping nor the active controller can change while a drone is connected.

## Try the simulator

Use **F9** to start a local session and **F8** for the viewer. In **Settings → Video**, drag an indicator or focus it with Tab and move it with the arrow keys. Hold Shift for one-point steps. **Shortcuts** and **System** include the manual.

### Autopilot example

With no equipment connected, open **F10 → Mission**. Select **Follow me**, **Watch** or **Scan** and check the route. Choose **Prepare simulation**, wait for the viewer and confirm with **Start simulation**. Press Space or select **Take control** to interrupt. Try **Simulate loss → Review event** to inspect the last trace in F4. It stays in memory until a new exercise starts, the scene resets or you leave with F9. In **Watch**, a virtual walker crosses a fixed area. Select **View crossing** in F4 to pause at entry. This is a scripted event. In **Scan**, choose a preset or open **Resize area**. Drag the white handle or use the buttons to adjust width (4–9 metres) and depth (8–20 metres in four-metre steps). **Apply** saves the size for the next rehearsal. F4 shows completed and unfinished strips at the selected time. **Resize area** in F4 reuses those dimensions in front of the virtual drone at its current position. Editing leaves the original replay intact. A strip counts only when the simulated drone reaches its end. The count says nothing about which objects were visible. **Delete replay** asks for confirmation and leaves recorded flights intact. These exercises run in the assisted simulator only.

Open **F10 → Mission → Counting example** and select **Review sample crossing**. The example shows how four vehicles were counted and one was excluded. Switch between the two sample tracks and return to Mission. The five tabs let you rehearse changes to the task, language, vision, memory and limits. Each tab keeps its own draft. **Apply changes** affects only the current tab for this session. The example uses fixed data. It does not start a microphone, run a model or move an aircraft. The DJI Neo remains under manual control.

![Autopilot mission preferences and the sample crossing](../../site/grafito/autopilot-en.webp)

### Broadcast rehearsal

1. Start the simulator with **F9**. Open **Settings → Broadcast** or press **Shift+E**. Select the sample destination or enter a fictitious server such as `rtmps://directo.example/live` and a separate dummy key. Only hosts ending in `.example` are accepted. Never enter real credentials.
2. Choose a clean picture or overlays, resolution and bitrate. The test only checks the format locally. It cannot confirm that a server accepts the stream.
3. Start the simulation. The cockpit and viewer show the rehearsal separately from **REC**. Try **Simulate outage**, then reconnect. Stopping the rehearsal requires confirmation. **Esc** cancels the confirmation.
4. Starting the simulation or leaving the panel clears the destination and key. No video leaves the computer. Recording works independently.

![Camera streaming rehearsal with dummy destination, sample image, resolution and bitrate](../../site/grafito/emision-en.webp)

## Record and review

Where the link supports it, **Record** starts HEVC recording and **Stop** ends it. Cometa remuxes the recording to MP4. **Photo** saves a still. To capture telemetry, enable **CSV telemetry** in **Settings › Video**. If the flight list is empty, **Configure CSV** takes you there.

With an HDMI input, **R** or controller **X** captures clean and annotated video with a shared timeline. The video carries a status plate with the capture phase and negotiated format (also with ELRS and the menu closed). Capture v2 rejects 4K and uncompressed 1080p YUYV422, requests NV12 on macOS and MJPEG on Windows, caps recording at 30 fps, keeps the MP4 open across a short signal gap with a `gap` row in `timeline.jsonl` without repeating a stale frame, warns below 1.9 GB free and closes its thread within 2 s. With a Neo session and a capture device at once there is dual-source PiP: a full main picture and a secondary one up to 426×240, with no horizon or altitude; **V** or a tap on the inset swaps which one is large without retargeting the recording, photo, Vision or HUD source. Pausing Vision hides the inset after 400 ms without changing control input; demo or a single source has no PiP. The harness can write `pipeline-p95.json` and leaves `approved_on_legion` false, so PiP is not cleared for flight until a Legion Go run is reviewed. For native HEVC, enable **Dual recording** under **F7 → Video** to add the two copies while keeping the original. [Recording formats and timing](../field-preview.md#set-up-the-hud-and-record).

**F4 → Missions** shows session history, photographs, HiDPI offline vector maps (up to **House · z15** for the visible area), 1K–8K stitched WMS orthophotos (JPEG/PNG, exportable and deletable from **Saved maps**), and local PDF (with sharpest WMS or offline vector fallback) and GeoJSON exports. You can download the whole of Spain or the visible area for use without a connection. [Coverage and data locations](../field-preview.md#review-a-mission-offline).

In **Missions → Map** and **Map Studio** (**Shift+M**), spread two fingers to zoom in or pinch to zoom out. On a trackpad, move the pointer over the area first. On a touchscreen, start with both fingers inside the map. [Watch the map zoom (GIF)](../img/grafito/map-zoom.gif).

Switch layers directly on the map. Under **Explore**, choose **El Encinar · Simulator** and then **Compare** to inspect the included orthophoto and terrain offline. Drag the divider or focus it and press the arrow keys. Press **Enter** to center it and **Esc** to return. The example terrain is for practice. It does not supply elevation data for an exported route.

![Map Studio replay with the route over aerial imagery and contour lines](../../site/grafito/map-compare-en.webp)

History, Player and Charts share the selected mission. In **Saved maps**, export a sheet as PNG or JPEG. The preview adapts to your GPU. The file keeps the original resolution. Keep the image, its matching world file (`.pgw` for PNG or `.jgw` for JPEG) and the `.prj` file together when importing them into a GIS.

Download the [example log](../examples/oaks.csv?raw=true) and choose **F4 → Missions → History → Open CSV…**. In **Charts**, click the spike at **03:14**. Choose **View table** to inspect the nearest sample, then **Back to charts** to return to the same instant. The aircraft is at 26.8 m with 74% battery. The last telemetry sample is 74 ms old. Video latency is a separate measurement. Missing readings leave gaps.

![Charts at the same instant in a 4 minute 32 second session](../../site/grafito/charts-en.webp)

Choose **Player** for the selected session. Where available, switch between the clean image and the HUD. A gap between clips clears the picture. Older recordings without per-frame times show an approximate alignment. The example log includes telemetry only. Press **Play** to follow the route on the map. Select the route preview to open **Map**. [Review a recorded flight](../flight-review.md) to compare tracks, find missing readings and export SRT or JSON.

In **F7 → UAS zones**, download or update the official ENAIRE geographical zones (AIP UAS: aeronautical, urban and infrastructure). Toggle the layer and its categories; in the Missions map and Map Studio they show their colour, names when zoomed in and a hover card with type, limits and contact. The page checks your position and the drone position against the loaded zones. **My location**, on both maps, centres the view on the pilot position or falls back to the drone, the home point or the last known position. The layer is indicative and does not replace the official ENAIRE viewer or current regulations.

In **Log** (F3), search by severity, time or message. **Copy** and **Save** export a summary of connection stages and counters. Raw log messages stay on the device.

Open **Controls and alerts** in F3 to check recent input changes and sound requests. For Neo sessions, the log distinguishes the selected source (Controller or Keyboard), local sends and link activity; diagnostics include the altitude datum, negotiated capture format and a redacted network summary. A local send only confirms that the operating system accepted a packet. Video may continue while control traffic stalls. If prompted to **Release the flight keys**, release all direction keys before pressing a new one. This prevents a held key from resuming after a menu, focus change or controller switch. Save the summary to investigate a problem without repeating the flight.

## Local Vision

**Vision** runs experimental ONNX detection on this device. Open **F2 → Model store**. The store lists 12 models. You can download **21 weights across 11 models** and import BAMBI from a local ONNX file. Opening a model page downloads nothing. [Tour the Model store (GIF)](../img/grafito/model-store.gif).

1. Search by model or variant. For a model with a single weight, select **Download** directly in the list. For a model with several weights, choose **View options**, select a variant and then **Download**.
2. Cometa checks the file size and SHA-256. Cometa publishes its ONNX conversions of MegaDetector V6 MIT and RF-DETR Medium on GitHub. Other downloads come from Hugging Face.
3. Choose **Verify files** to check installed weights, including inactive ones. If a download is damaged, open its model and download the affected variant again. For BAMBI, use **Import ONNX** with the matching file. Run **Test** to check the model on this computer.

Windows Setup, the portable Windows ZIP and the Mac app include ONNX Runtime for CPU. Model weights are separate downloads.

- **Windows** · Look in `models` beside `cometa.exe`. GPU acceleration through DirectML is optional.
- **Mac** · The app stores weights in `~/.cometa-rs/models`. Replacing `Cometa.app` leaves them in place.

Set `COMETA_MODELS_DIR` to use another folder. See the [Vision reference](../vision.md) and [model registry](../MODELO-REGISTRO.md) for model formats and limits.

For YOLO26, choose a size from n to x and FP16 or FP32 precision. **This device** estimates how well the variant will run. To try it on video, choose **Use live**. Select a model suited to your scene. Fire & Smoke looks for possible smoke and flames, DeepForest locates tree crowns and European Birds classifies close-up photos.

In the demo, **GUIDE** marks scene annotations while detection is off. [Compare the guide and the actual model output](../field-preview.md#tell-a-guide-from-a-detection).

## Assistant

**Assistant** (F6) separates Ollama on this computer from external services. Choosing an external provider and sending a question shares session context, including approximate location and recent sightings, with that provider. The assistant can answer questions about the session. It has no flight controls.

## Local web panel

The local web panel is **off by default**. Turning it on under **F7 → System → Local web panel** starts a read-only HTTP server on `127.0.0.1:8090` (configurable port). It shows the mission history (with every flight's route on the map), flight detail with a compare picker for a second mission, the player, charts, files, a **gallery** of mission videos, photos and sightings, and a read-only **live cabin** card. It never flies, records, changes drone settings or writes to the flights folder.

- **Scopes.** *This computer only* (loopback, no code), *Local network* (any device on the LAN with the 6-digit pairing code or QR) and *Tailscale* (Tailscale interface only). LAN and Tailscale are explicit opt-ins; the router opens no ports.
- **Pairing and sessions.** The code is regenerated when the panel restarts. Paired devices can be revoked from the same settings screen. The session cookie is `HttpOnly; SameSite=Strict` and lasts 30 days; only a SHA-256 hash is stored in `panel_devices.json`.
- **Limits in 1.11.1.** The local panel has no accounts; for remote access use the optional **Cometapp Cloud** (see the [Cloud guide](../COMETAPP-CLOUD.md)). The web interface follows the browser language (English or Spanish, or `?lang=`). Plain HTTP on the local network (use Tailscale for untrusted networks). PDF and GeoJSON downloads require those files to already exist in the mission; the panel does not generate them. Video playback needs `clean.mp4` or `hud.mp4` in the mission.

See the [Spanish guide](../PANEL-WEB.md) for the full activation, security and scope details.

## Troubleshooting

- **The app fails at launch.** On Windows, run [Setup](install.md#windows-x64-installer) or extract the entire portable ZIP to a writable folder. On Mac, check for Apple Silicon and macOS 14 or later and follow the [Mac guide](../macos.md).
- **The controller looks silent.** Check **Controller** (F5): it lists the connected controllers and their input readings. If another one is active, choose yours with **USE THIS ONE**. On a Legion Go, check whether another app has taken the controller.
- **Vision says “not available”.** Check the reason in **Vision**. In the **Model store**, select **Verify files** and choose **Test** for an installed model.
- **A connection says “In development”.** The driver is still in development. See the [compatibility guide](../COMPATIBILITY.md).

The [full FAQ](../FAQ.md) is available in Spanish.
