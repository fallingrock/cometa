# Banco USB (comprobación física en mesa)

Guía corta para revisar una controladora Betaflight por USB desde **CONEXIÓN › Betaflight** en macOS o Windows (Legion Go). Pensada para el perfil **Meteor75 Pro P1 / HD** (Betaflight 4.5.3, placa `BETAFPVG473`) sin emisora.

> **Aviso:** Cometa solo lee, **no bloquea el armado** (no envía `MSP_SET_ARMING_DISABLED`, ni CLI, ni motores, ni RC, ni calibraciones, ni borrado de flash). Quita siempre las hélices antes de conectar la batería.

## Antes de enchufar

- Hélices fuera y **batería desconectada** (solo alimentación USB).
- Cable USB de **datos** (no solo carga).
- Cierra el Betaflight Configurator y cualquier otra aplicación que pueda abrir el puerto serie (solo un cliente por puerto).
- Abre Cometa sin sesión de vuelo activa (ni demo) y entra en **CONEXIÓN › Betaflight**.

## A. Enumeración (2 min)

- [ ] Al enchufar el dron aparece un puerto nuevo en la lista sin que Cometa lo abra todavía.
- [ ] Comprueba el VID:PID mostrado: esperado `0483:5740` (STM32 VCP; también se admiten VCP de GD32/AT32).
- [ ] Aparece un hash corto `#…` para el número de serie USB (enmascarado; Cometa nunca muestra ni exporta el UID/serie en claro).
- [ ] En Windows: anota el puerto `COM` asignado, pulsa **CONECTAR**, desenchufa y vuelve a enchufar el USB, y confirma que Cometa pasa a espera y reconecta automáticamente al reaparecer el puerto.

## B. Identidad (1 min)

- [ ] Firmware `BTFL 4.5.3`, API MSP `1.46`.
- [ ] Placa `BETAFPVG473` (`SG47`, fabricante `BEFH`).
- [ ] Contador de peticiones MSP subiendo y **rechazadas por la lista blanca = 0**.
- [ ] Pulsa **EXPORTAR INFORME** (o `X` en el mando) y confirma que se crean los archivos `.md` y `.json` en `banco/` con el UID y el serie USB enmascarados.

## C. Estado en mesa (5 min)

- [ ] **Banderas de armado (B08):** solo `RXLOSS` y `DSHOT_TELEM` (normales en USB sin emisora ni batería). Si aparece `CLI`, quedó una sesión de CLI abierta: desenchufa el USB y vuelve a enchufarlo.
- [ ] **Sensores y bucle (B05–B07):** acelerómetro y giroscopio presentes (sin barómetro/brújula/GPS), ciclo ~309 µs, carga de CPU moderada (~35 %), errores I2C = 0 y temperatura del procesador < 60 °C tras 1 min.
- [ ] **Reposo plano 5 s (B09–B12):** acelerómetro calibrado y cerca de `1.0 G`, giroscopio cerca de `0 °/s` sin deriva, `roll` y `pitch` < 3°.
- [ ] **Orientación en vivo:** inclina el dron ~30° hacia cada lado (morro arriba/abajo, derecha/izquierda) y comprueba que el modelo de alambre y los ángulos responden en el sentido correcto.
- [ ] **Batería (B16–B17):** aparece «Sin batería: solo USB» (`0S`, ~0,7 V).
- [ ] **Caja negra / flash (B19):** 16 MB detectados y listos, barra de uso coherente.
- [ ] **Perfil esperado (B20–B22):** modos (`ARM` AUX1 1700–2100, `ANGLE`/`HORIZON` AUX2, `TURTLE` AUX3, `BEEPER` AUX4), puertos serie (`VCP` MSP, `UART3` RX CRSF) y failsafe (`DROP`, 1,5 s) en verde.

## D. Receptor sin emisora y cámara (2 min)

- [ ] **Radio (B15):** marcada `N/A` sin emisora; `RXLOSS` activo y canales congelados es el estado esperado hasta enlazar una emisora. No intentes hacer *bind* sin una emisora delante.
- [ ] **Cámara (capturadora):** la controladora no envía vídeo por USB. Si tienes una capturadora HDMI conectada a las gafas o al receptor de vídeo y abierta en **CONEXIÓN › BETAFPV**, su imagen aparece en el bloque «Cámara (capturadora)»; sin ella, Cometa muestra el aviso correspondiente.

## Fuera del alcance de esta revisión

Esta versión del banco es exclusivamente de lectura por MSP: no descarga ni borra la flash de Blackbox, no entra en CLI y no prueba motores. Cualquier prueba con batería o emisora se hace siempre con las hélices quitadas.
