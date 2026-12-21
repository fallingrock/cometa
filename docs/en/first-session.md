# First session and safety

[Documentation](README.md) · [Castellano](../primer-vuelo.md)

## Try the flight deck

Choose **Fly in simulator** on the home screen or press **F9**. On a Mac keyboard you may need **Fn** as well. The demo starts in a stable hover and works offline. Use the sticks or **WASD** and the arrow keys to explore. Press **B** to land.

The simulator combines PNOA aerial imagery with terrain data from IGN and renders trees in 3D. The scenery is included with Cometa. Try **F7 → Practice** to change the camera angle or graphics quality. The demo uses your battery, geofence and return-to-home settings. Settings changes made during practice last only for that session, except for your language choice.

Open the menu with **M**, try the input panel with **F5** and review the log with **F3**. Press **F8** to switch between cockpit and viewer. **F11** toggles the application window between full screen and windowed mode. **Esc** opens **Pause**, where you can restart, open **Simulator examples** or exit. **F9** also exits the demo. A DJI **RC-N3** linked to a Neo hides the aircraft from Cometa; unlink it and power-cycle the drone.

The [Autopilot example and broadcast rehearsal](use.md#try-the-simulator) use simulated data only. The physical controller and Legion Go touch interface have yet to be retested with this version of Cometa.

## Check the connection on the ground

Use the [compatibility guide](../COMPATIBILITY.md) to check your model, the connection method and the test coverage. On a hardware-tested connection, start with the aircraft on the ground and the app in **SAFE** (**SEGURO** in the Spanish interface), the video-only mode. Check that the video is live, telemetry is fresh and the controller reports centered sticks and released buttons. Verify the battery, GPS and home point. Check the manufacturer's flight requirements and the local flying area before you fly.

The first-generation hardware-tested driver starts live sessions in **SAFE** and neutralizes stick input there. After the controller reconnects or control is enabled, the engine waits for centered sticks and released buttons before accepting input. The experimental ELRS driver also starts in **SAFE** and asks for confirmation before enabling control. Gain, expo and dead zone apply at once. Stick mode and axis inversions apply when control is enabled again. Battery landing, geofence and GPS takeoff do not act on ELRS. ELRS was bench-tested with props off on 2026-12-18 (Micro TX 1 W and Meteor75 Pro P1); it is not validated in flight. With propellers removed, check that after arming and centering both sticks, **Start climb** enables manual throttle at minimum. Center holds the current throttle percentage. Altitude remains manual. Full down locks minimum throttle until you center both sticks and press **Start climb** again.

## Understand the test coverage

Ground tests cover the connection, video and telemetry on the aircraft listed as hardware-tested. Airborne failsafes and forced landing remain unvalidated. Keep the manufacturer's documented flight and recovery procedures available.

For a simulated check without a drone, quit Cometa first.

- **Windows** · In PowerShell, from the app folder, run `Start-Process -FilePath .\cometa.exe -ArgumentList '--firefight' -Wait -RedirectStandardOutput "$env:TEMP\cometa-firefight.txt"` and read the output in `$env:TEMP\cometa-firefight.txt`.
- **Mac** · In Terminal, run `/Applications/Cometa.app/Contents/MacOS/Cometa --firefight`. Use `~/Applications/` instead of `/Applications/` if installed for your account only.

The check simulates link loss, low battery, gamepad loss, video and geofence scenarios. The [detailed safety reference](../primer-vuelo.md) describes the exact triggers, actions and driver-specific limits.
