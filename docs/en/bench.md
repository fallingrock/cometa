# USB bench

Check a Betaflight flight controller on the table over its USB cable, on macOS or Windows. Cometa **only reads**: it does not configure, calibrate, spin motors, erase the memory or flash firmware. Do that in Betaflight Configurator.

> **Remove the propellers before connecting a battery.** Cometa does not block arming.

The profile checks compare the board with a **Meteor75 Pro P1 / HD** (Betaflight 4.5.3, `BETAFPVG473` board). The bench has been tested with captures and a simulated board; **it still has to be checked with a real one**.

![USB bench with the drawing of the board and the summary of checks](../img/app/bench-en.webp)

## Connect

1. Close Betaflight Configurator: only one program can use the port.
2. Use a data cable, with no battery.
3. Leave the simulator and disconnect any drone.
4. Go to **Connection › Betaflight**, choose the **Board** and press **Connect**. Listing the ports does not open any.

The drawing tilts like the real board, with **Pitch** (positive with the nose up), **Roll** and **Heading** below. The five sections are along the bottom. **Disconnect** closes the port. While you are on this page, the flight buttons of the controller do nothing.

## Summary

It says **All in order** or how many things need checking, each with its explanation. What passed folds under **Checks passed**, and what does not apply under **Not checked**.

| Check | Expected |
|---|---|
| Connection, firmware and board | Betaflight, API 1.46 to 1.49. Profile: 4.5.3 and `BETAFPVG473` |
| Sensors | Gyro and accelerometer, no barometer, compass or GPS |
| Cycle and load | 280 to 340 µs, load under 70 %, no I2C errors |
| Processor temperature | Under 70 °C |
| Arming flags | Normal on the table include `RXLOSS` (no radio) and `DSHOT_TELEM` (no battery). Clear `CLI` by unplugging and plugging in again |
| At rest | Flat (under 3°), 1 G and a still gyro |
| Battery | Without one, **No battery, USB only**. With one, 1S, 3.7 V or more and under 0.3 A idle |
| Black box | Ready and less than 80 % used |
| Modes | `ARM` AUX1 1700–2100, `ANGLE` AUX2 900–1300, `HORIZON` AUX2 1300–1700, turtle AUX3 1700–2100, `BEEPER` AUX4 1700–2100 |
| Receiver and ports | CRSF on `UART3`, `VCP` for MSP. Warns if `TELEMETRY` is off; fails with `RX_MSP` |
| Configured failsafe | `DROP` with 1.5 s |

With another Betaflight board, whatever belongs to the profile moves to **Not checked**.

If it says the drone is armed, remove the battery without putting your hands near the propellers.

- **Save the report** writes an `.md` and a `.json` where you choose. The board identifier and USB serial number are masked.
- **Look for new versions** asks GitHub only when pressed and keeps the answer for 24 hours.
- At the bottom, **reads requested** and **refused**: refused must be 0.

## Axes

Checks that the board turns the way it should. With no battery, press **Start the check** and make the six movements, coming back to flat after each: tilt right and left, raise and lower the nose, turn right and left.

Each step says **Responds correctly**, **Responds backwards**, **Another axis moves** or **No response**. If you do not get 6 of 6, check the board orientation in Configurator before flying.

## Receiver

Shows the channels and both sticks. With no radio it says so, which is normal. With a bound one, each bar must follow its stick or switch.

## Failsafe

Checks what the board does if it loses the radio. Remove the propellers, press **Start the check** and follow the steps: with the radio on, switch it off, let Cometa see the throttle drop (to 1050 µs or less) and switch it on again. It fails if the receiver does not notice within 15 s or the throttle does not drop.

It is a table test: it does not replace testing your equipment's failsafe as its maker says.

## Black box

**Download the black box** copies the memory to an `.bbl` file on your computer and reads it back to check its SHA-256. The board is not erased. Live reading stops during the download, which you can cancel. It is not possible with the board armed, with an empty memory or with firmware without MSP v2. When done it lists the flights with date (or **No date**), voltage and size.

## If something fails

- **The board does not appear**: try another cable. The list only shows USB ports of flight controllers.
- **Port busy**: close Betaflight Configurator.
- **It gets unplugged**: Cometa waits 8 s and reconnects by itself. If it does not come back, unplug it and plug it in again.
