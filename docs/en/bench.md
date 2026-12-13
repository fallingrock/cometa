# USB bench (physical check on the table)

A short guide to checking a Betaflight flight controller over USB from **CONNECTION › Betaflight** on macOS or Windows (Legion Go). Written for the **Meteor75 Pro P1 / HD** profile (Betaflight 4.5.3, `BETAFPVG473` board) with no transmitter.

> **Warning:** Cometa only reads. It **does not block arming** (it sends no `MSP_SET_ARMING_DISABLED`, no CLI, no motor or RC commands, no calibrations, no flash erase). Always remove the propellers before connecting a battery.

## Before you plug in

- Propellers off and **battery disconnected** (USB power only).
- A **data** USB cable (not a charge-only one).
- Close Betaflight Configurator and anything else that could open the serial port (one client per port).
- Open Cometa with no flight session active (and no demo) and go to **CONNECTION › Betaflight**.

## A. Enumeration (2 min)

- [ ] Plugging the drone in adds a new port to the list **without Cometa opening it yet**.
- [ ] Check the VID:PID shown: expect `0483:5740` (STM32 VCP; GD32/AT32 VCPs are also accepted).
- [ ] A short `#…` hash appears for the USB serial number (masked; Cometa never shows or exports the UID/serial in clear).
- [ ] On Windows: note the `COM` port, press **CONNECT**, unplug and replug the USB, and confirm Cometa waits and reconnects on its own when the port comes back.

## B. Identity (1 min)

- [ ] Firmware `BTFL 4.5.3`, MSP API `1.46`.
- [ ] Board `BETAFPVG473` (`SG47`, manufacturer `BEFH`).
- [ ] The MSP request counter rises and **white-list rejections stay at 0**.
- [ ] Press **EXPORT REPORT** (or `X` on the gamepad) and confirm the `.md` and `.json` files land in `banco/` with the UID and USB serial masked.

## C. State on the table (5 min)

- [ ] **Arming flags (B08):** the normal ones on the table are `RXLOSS`, `DSHOT_TELEM` and, after using Configurator, `CLI` (the firmware leaves the CLI flag set). Any of the three is expected with no transmitter and no battery. If a different one appears, look at it before flying.
- [ ] **Sensors and loop (B05–B07):** accelerometer and gyroscope present (no barometer/magnetometer/GPS), loop ~309 µs, moderate CPU load (~35 %), I2C errors = 0, processor under 60 °C after 1 min.
- [ ] **Flat and still for 5 s (B09–B12):** accelerometer calibrated and near `1.0 G`, gyroscope near `0 °/s` with no drift, `roll` and `pitch` under 3°.
- [ ] **Live attitude:** tilt the drone about 30° each way (nose up/down, right/left) and check the wireframe and angles respond in the right direction.
- [ ] **Battery (B16–B17):** shows «No battery: USB only» (`0S`, ~0.7 V).
- [ ] **Blackbox / flash (B19):** 16 MB detected and ready, usage bar consistent.
- [ ] **Expected profile (B20–B22):** modes (`ARM` AUX1 1700–2100, `ANGLE`/`HORIZON` AUX2, `TURTLE` AUX3, `BEEPER` AUX4), serial ports (`VCP` MSP, `UART3` RX CRSF) and failsafe (`DROP`, 1.5 s) all green.

## D. No transmitter, and the camera (2 min)

- [ ] **Radio and channels (B14–B15):** with `RXLOSS` set and no transmitter, both **B14 (RC channels)** and **B15 (ELRS link)** show **N/A («No transmitter · not applicable»)**, not a failure. The `MSP_RC` bars stay still until a transmitter is bound. Do not try to bind without a radio in hand.
- [ ] **Camera (capture card):** the flight controller sends no video over USB. If you have an HDMI capture card fed by the goggles or the video receiver and open it in **CONNECTION › BETAFPV**, its image appears in the «Camera (capture card)» block; without one, Cometa shows the matching notice.

## E. Full bench: axes, MSP config, Blackbox, re-enumeration and busy port (5–8 min)

- [ ] **Guided axis test (B13):** in the **Live** block, press **Start axis test** with the drone flat and follow the 6 steps (roll right/left, pitch nose up/down, yaw clockwise/counter-clockwise). Confirm `6/6` in green (**PASS**); if an axis comes out inverted or swapped (**WARN**) or silent (**FAIL**), check board orientation in Configurator before flying.
- [ ] **Receiver with a transmitter (B14–B15, once bound):** confirm `RXLOSS` clears, channels 1–4 move smoothly across 1000–2000 µs (without freezing for 5 s), `AUX1`–`AUX4` switch the expected modes and the RSSI in `MSP_ANALOG` is above 150.
- [ ] **MSP configuration (B20–B22):** check the **MSP configuration (B20–B22)** block against the **Meteor75 Pro P1 / HD** profile:
  - **B20 (Modes):** `ARM` AUX1 1700–2100, `ANGLE` AUX2 900–1300, `HORIZON` AUX2 1300–1700, `FLIP OVER AFTER CRASH` AUX3 1700–2100, `BEEPER` AUX4 1700–2100, and no orphan modes outside `MSP_BOXIDS`.
  - **B21 (Features and ports):** `RX_SERIAL` on, provider `CRSF` (value 9), `UART3` = `RX`, `VCP` = `MSP`. An amber warning is expected if `TELEMETRY` is off; a red **FAIL** if `RX_MSP` is on.
  - **B22 (Failsafe):** `DROP` with a `1.5 s` delay.
- [ ] **Firmware against the latest (B03):** press **Check latest version** (it only queries GitHub on demand and caches for 24 h). Offline it must show the clean **«Not checked (offline)»** state. Online it must tell a same-branch update (`4.5.3 → 4.5.5`) from the major jump (`2026.12.2`, API `1.46 → 1.49`) and offer the link to the official Configurator (Cometa never flashes).
- [ ] **Blackbox download (.bbl) over MSP v2:** with the drone disarmed and on MSP v2, press **DOWNLOAD BLACKBOX (.BBL)** in the **Blackbox (flash)** block. Confirm:
  - Live polling pauses during the read and the bar reaches 100 % (on the Meteor75 Pro with the factory backup: `1 269 760 B`).
  - When it finishes, the **SHA-256 verified** badge appears (checked by reading the `.bbl` back from disk) along with the `H Product:` headers with offset, useful size, `Log start datetime` (or «No RTC» for `0000-01-01`) and `vbatref`.
  - A download the FC cuts short is rejected with «Descarga incompleta» and no file is written.
  - Cross-check the SHA-256 against the out-of-repo backup (`backup/SHA256SUMS`; note the reference attachment had 2048 extra `0xFF` padding bytes). **Cometa never erases the flash.**
- [ ] **USB re-enumeration (~8 s):** while live, unplug the USB and plug it back in within 8 s (on Windows, even if the `COM` number changes). Cometa must wait, find the controller again by `serial_hash` / VID:PID and reconnect by itself. If it does not return within 8 s, it must show the unplug/DFU notice.
- [ ] **Busy port (exclusive COM on Windows):** open Betaflight Configurator on the same port and press **CONNECT** in Cometa. It must fail at once with the specific **port busy** message telling you to close Configurator, never hang.

## Out of scope (100 % read-only)

Cometa's USB bench is read-only over MSP (`link::ALLOWED`): it never sends `MSP_SET_ARMING_DISABLED`, `MSP_DATAFLASH_ERASE`, `MSP_SET_MOTOR`, `MSP_SET_RAW_RC`, `MSP_ACC_CALIBRATION`, `MSP_REBOOT`, `MSP_EEPROM_WRITE` or any CLI write command. Accelerometer calibration, flash erase, firmware flashing and motor tests stay in the official Betaflight Configurator. Any test with a battery or transmitter is always done with the propellers off.
