# First session and safety

[Documentation](README.md) · [Castellano](../primer-vuelo.md)

## Try the flight deck

Run `cometa.exe --demo`, or choose **Fly in simulator** on the home screen (or press **F9**). Cometa simulates a drone without opening any connection: the demo starts in a stable hover, so move the sticks (or WASD and the arrow keys) to fly and land with **B**. **Esc** opens **Pause** — **Continue**, **Restart**, **On the ground**, **Vision examples** and **Exit demo** — and **F9** also exits the demo. The demo rehearses with your real battery, geofence and return-to-home settings; settings changed inside the demo are not saved, except the language. Its camera shows IGN's PNOA aerial photo of a dehesa north of Madrid. The photo ships with Cometa and works offline; trees and tracks look flat. Open the menu with **M**, try the input panel with **F5**, and review the log with **F3**. Press **F11** for full screen.

## Check the connection on the ground

Use the [compatibility guide](../COMPATIBILITY.md) to check your model, the connection method and the test coverage. On a hardware-tested connection, start with the aircraft on the ground and the app in **SAFE** (**SEGURO** in the Spanish interface), the video-only mode. Check that the video is live, telemetry is fresh and the controller reports centered sticks and released buttons. Verify the battery, GPS and home point. Check the manufacturer's flight requirements and the local flying area before you fly.

The first-generation hardware-tested driver starts live sessions in **SAFE** and neutralizes stick input there. After the controller reconnects or control is enabled, the engine waits for centered sticks and released buttons before accepting input. The experimental ELRS driver also starts in **SAFE** and asks for confirmation before enabling control. Gain, expo and dead zone apply at once; stick mode and axis inversions apply when control is enabled again. Battery landing, geofence and GPS takeoff do not act on ELRS. Treat ELRS as a bench integration until it is validated with hardware.

## Understand the test coverage

Ground tests cover the connection, video and telemetry on the aircraft listed as hardware-tested. Airborne failsafes and forced landing remain unvalidated. Keep the manufacturer's documented flight and recovery procedures available.

```text
cometa.exe --firefight
```

This command runs the engine in a simulated bench without a drone. It covers link loss, low battery, gamepad loss, video and geofence scenarios. It verifies software behavior under simulated inputs. The [detailed safety reference](../primer-vuelo.md) describes the exact triggers, actions and driver-specific limits.
