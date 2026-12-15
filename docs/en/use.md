# Using Cometa

[Documentation](README.md) · [Castellano](../uso.md)

Cometa follows your system language at startup and uses English if that language is unavailable. To save a different language, open **F7 → System → Language** or use the selector at the bottom of the **M** menu. Choose **System** to follow your device again.

Some screenshots show an earlier Spanish interface. Follow the key assignments below. The [field guide](../field-preview.md) covers the viewer and cockpit views, the model store, offline maps and the minimap.

## Flight deck

**Connect** starts the Bluetooth and Wi-Fi connection. Choose **Other links** (F1) for manual setup, serial links and the status of each integration. Check [drone compatibility](../COMPATIBILITY.md) before choosing a connection.

![Cometa at startup with the two connection options and no telemetry](../img/inicio.jpg)

The top bar shows the link, flight time, GPS, mode, control state and battery. Select the link to inspect its status. The **Flight** and **Camera** rails flank the camera feed. Landing controls stay in place when a message in the left rail needs scrolling. Flight alerts remain visible above the menu.

**Blocky or frozen video.** A console message such as `Could not find ref with POC` means the HEVC decoder is missing a reference picture. Cometa requests a new keyframe and skips damaged pictures while recovering. Wait for a stable, moving feed before takeoff. Press **K** to request another keyframe. If the problem recurs, save the diagnostic summary from **F3**. Avoid sharing raw logs because they may include private data.

The bottom strip pairs each reading with its unit and shows a dash for missing values. **GPS · HOME** indicates that the home point is set. The example below uses simulated telemetry and an AI-generated landscape.

![Simulated camera feed, heading, artificial horizon and telemetry](../img/hud.jpg)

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
| **F11** | Toggle fullscreen |

For connection controls, gamepad mappings and flight commands, see the [detailed controls reference](../uso.md) and [safety guide](first-session.md).

## Find a setting

Open **Settings** (F7). Type one or more words to search all categories, in any order and with or without accents. For example, `version diagnostics` finds **About**. Select **Clear** to clear the search or choose a category to go there directly.

| Category | Controls |
|---|---|
| **Flight** | Profiles, stick response, mode and axis inversion |
| **Safety** | Battery, geofence, GPS, video-only mode, pilot position and the drone's last position |
| **Video** | HUD, recording, CSV telemetry and the demo video source in demo mode |
| **Practice** | Simulator, controls and graphics quality |
| **Links** | ELRS serial link and HDMI capture |
| **Shortcuts** | Keyboard, D-pad and session actions |
| **System** | Updates, version, diagnostics, release notes and licenses |

![Settings showing flight profiles and stick response controls](../img/ajustes.jpg)

The **Links** page scans for serial ports and capture devices in the background. Choose the module’s port if more than one appears. Select **Scan** after plugging in a device to refresh the list. In an ELRS session, the flight deck displays the fixed control state and offers a shortcut to external video. See the [limits of experimental links](../COMPATIBILITY.md#experimental-links-and-video-inputs).

**Controller** (F5) shows the current stick assignments. The assignments for Mode 1 depend on the active link. Use **Shortcuts** for keyboard and D-pad controls.

**DJI Neo with a keyboard.** When no controller is detected, release the flight keys and press **T** in the active window. Review the preflight message and confirm on screen or cancel with **Esc**. Pressing **T** alone cannot launch the Neo with keyboard controls. Losing window focus cancels the dialog. If a controller connects or disconnects before you confirm, restart the preflight check. Without a confirmed home point and reliable positioning, do not rely on automatic return or the distance geofence. This workflow has been tested with simulated telemetry only.

With several controllers connected, choose the one that flies with **USE THIS ONE**; the new one waits for centered sticks before it takes over. To fly with a gamepad Cometa does not recognise, or with an EdgeTX or Radiomaster radio in USB joystick mode, press **SET UP**. The wizard asks you to move both sticks to their limits, push each stick in the direction it names and press the button or flip the switch for each action, then saves the mapping for that controller in `mandos.json`. A radio throttle without a spring holds altitude at mid-travel; after the radio connects, Cometa does not know where that throttle sits until it moves, so until then it acts as if no controller were connected. **DELETE PROFILE** returns to the standard mapping. Neither the mapping nor the active controller can change while a drone is connected.

## Record and review

Where the link supports it, **Record** starts HEVC recording and **Stop** ends it. Cometa remuxes the recording to MP4. **Photo** saves a still. To capture telemetry, enable **CSV telemetry** in **Settings › Video**. If the flight list is empty, **Configure CSV** takes you there.

With an HDMI input, **R** or controller **X** captures clean and annotated video with a shared timeline. For native HEVC, enable **Dual recording** under **F7 → Video** to add the two copies while keeping the original. [Recording formats and timing](../field-preview.md#set-up-the-hud-and-record).

**F4 → Missions** shows session history, photographs, HiDPI offline vector maps (up to **House · z15** for the visible area), 1K–8K stitched WMS orthophotos (JPEG/PNG, exportable and deletable from **Saved maps**), and local PDF (with sharpest WMS or offline vector fallback) and GeoJSON exports. You can download the whole of Spain or the visible area for use without a connection. [Coverage and data locations](../field-preview.md#review-a-mission-offline).

In **Saved maps**, export a sheet as PNG or JPEG. The preview adapts to your GPU. The file keeps the original resolution. Keep the image, its matching world file (`.pgw` for PNG or `.jgw` for JPEG) and the `.prj` file together when importing them into a GIS.

Download the [example log](../examples/oaks.csv?raw=true) and choose **F4 → Missions → Charts → Open CSV…**. Click the spike at **03:14**. The aircraft is at 26.8 m with 74% battery. The last telemetry sample is 74 ms old. Video latency is a separate measurement. Missing readings leave gaps.

![Charts at the same instant in a 4 minute 32 second session](../img/readme/charts-en.webp)

Choose **Player** for the selected session. Where available, switch between the clean image and the HUD. A gap between clips clears the picture. Older recordings without per-frame times show an approximate alignment. The example log includes telemetry only. [Review a recorded flight](../flight-review.md) to compare tracks, find missing readings and export SRT or JSON.

In **Log** (F3), search by severity, time or message. **Copy** and **Save** export a summary of connection stages and counters. Raw log messages stay on the device.

## Local Vision

**Vision** runs experimental ONNX detection on this device. Open **F2 → Model store**, select a variant and choose **Download**. Cometa checks the size and SHA-256 against the publisher’s latest revision on Hugging Face. If the hash is new to Cometa’s built-in catalogue, it tests the file locally before saving it.

Windows Setup, the portable Windows ZIP and the Mac app include ONNX Runtime for CPU. Model weights are separate downloads.

- **Windows** · Look in `models` beside `cometa.exe`. GPU acceleration through DirectML is optional.
- **Mac** · The app stores weights in `~/.cometa-rs/models`. Replacing `Cometa.app` leaves them in place.

Set `COMETA_MODELS_DIR` to use another folder. See the [Vision reference](../vision.md) and [model registry](../MODELO-REGISTRO.md) for model formats and limits.

For YOLO26, choose a size from n (5 MB) to x (223 MB). The **This device** line tells you whether it is **Recommended** for this computer. Test an example locally, then choose **Use live** for wildlife, smoke and fire, or crowns. Species and leaf analysis require close-ups. The demo displays scene annotations as **GUIDE** only while detection is off. [Compare the guide and the actual model output](../field-preview.md#tell-a-guide-from-a-detection).

## Assistant

**Assistant** (F6) separates Ollama on this computer from external services. Choosing an external provider and sending a question shares session context, including approximate location and recent sightings, with that provider. The assistant can answer questions about the session. It has no flight controls.

## Troubleshooting

- **The app fails at launch.** On Windows, run [Setup](install.md#windows-x64-installer) or extract the entire portable ZIP to a writable folder. On Mac, check for Apple Silicon and macOS 14 or later and follow the [Mac guide](../macos.md).
- **The controller looks silent.** Check **Controller** (F5): it lists the connected controllers and their input readings. If another one is active, choose yours with **USE THIS ONE**. On a Legion Go, check whether another app has taken the controller.
- **Vision says “not available”.** Check the reason in **Vision**. In the **Model store**, select **Verify files** and choose **Test** for an installed model.
- **A connection says “In development”.** The driver is still in development. See the [compatibility guide](../COMPATIBILITY.md).

The [full FAQ](../FAQ.md) is available in Spanish.
