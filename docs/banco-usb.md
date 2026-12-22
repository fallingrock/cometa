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
  - Con otra placa Betaflight válida, B04 avisa (no falla) y las comprobaciones del perfil Meteor75 (B02, B16 celdas, B20-B22) pasan a «no aplicable».
- [ ] Contador de peticiones MSP subiendo y **rechazadas por la lista blanca = 0**.
- [ ] Pulsa **EXPORTAR INFORME** (o `X` en el mando) y confirma que se crean los archivos `.md` y `.json` en `banco/` con el UID y el serie USB enmascarados.

## C. Estado en mesa (5 min)

- [ ] **Banderas de armado (B08):** las normales en mesa son `RXLOSS`, `DSHOT_TELEM` y, tras usar el Configurator, `CLI` (el firmware deja el CLI marcado). Cualquiera de las tres es esperable sin emisora y sin batería. Si aparece cualquier otra, revísala antes de volar.
- [ ] **Sensores y bucle (B05–B07):** acelerómetro y giroscopio presentes (sin barómetro/brújula/GPS), ciclo ~309 µs, carga de CPU moderada (~35 %), errores I2C = 0 y temperatura del procesador < 60 °C tras 1 min.
- [ ] **Reposo plano 5 s (B09–B12):** acelerómetro calibrado y cerca de `1.0 G`, giroscopio cerca de `0 °/s` sin deriva, `roll` y `pitch` < 3°.
- [ ] **Orientación en vivo:** inclina el dron ~30° hacia cada lado (morro arriba/abajo, derecha/izquierda) y comprueba que el modelo de alambre y los ángulos responden en el sentido correcto.
- [ ] **Batería (B16–B17):** aparece «Sin batería: solo USB» (`0S`, ~0,7 V).
- [ ] **Caja negra / flash (B19):** 16 MB detectados y listos, barra de uso coherente.
- [ ] **Perfil esperado (B20–B22):** modos (`ARM` AUX1 1700–2100, `ANGLE`/`HORIZON` AUX2, `TURTLE` AUX3, `BEEPER` AUX4), puertos serie (`VCP` MSP, `UART3` RX CRSF) y failsafe (`DROP`, 1,5 s) en verde.

## D. Receptor sin emisora y cámara (2 min)

- [ ] **Radio y canales (B14–B15):** con `RXLOSS` activo y sin emisora, tanto **B14 (Canales RC)** como **B15 (Enlace ELRS)** aparecen como **N/A («Sin emisora · no aplica»)** y no como fallo. Las barras `MSP_RC` permanecen estáticas hasta enlazar una emisora. No intentes hacer *bind* sin una emisora delante.
- [ ] **Cámara (capturadora):** la controladora no envía vídeo por USB. Si tienes una capturadora HDMI conectada a las gafas o al receptor de vídeo y abierta en **CONEXIÓN › BETAFPV**, su imagen aparece en el bloque «Cámara (capturadora)»; sin ella, Cometa muestra el aviso correspondiente.

## E. Banco completo: ejes, configuración MSP, Blackbox, reenumeración y puerto ocupado (5–8 min)

- [ ] **Test guiado de ejes (B13):** en el bloque **En vivo**, pulsa **Iniciar test de ejes** con el dron plano y sigue los 6 pasos (roll derecha/izquierda, pitch morro arriba/abajo, yaw horario/antihorario). Confirma `6/6` en verde (**PASS**); si un eje sale invertido o cruzado (**WARN**) o sin respuesta (**FAIL**), revisa la orientación de la placa en el Configurator antes de volar.
  - Convenio: Betaflight da el cabeceo positivo con el morro ABAJO; Cometa lo niega al decodificar (positivo = morro arriba). Los datos grabados antes de este cambio llevan el signo antiguo y no se convierten.
- [ ] **Receptor con emisora (B14–B15, cuando tengas emisora enlazada):** confirma que `RXLOSS` desaparece, los canales 1–4 se mueven suavemente entre 1000 y 2000 µs (sin quedarse congelados 5 s), `AUX1`–`AUX4` activan los modos esperados y el RSSI en `MSP_ANALOG` es > 150.
- [ ] **Configuración MSP (B20–B22):** revisa el bloque **Configuración MSP (B20–B22)** frente al perfil **Meteor75 Pro P1 / HD**:
  - **B20 (Modos):** `ARM` AUX1 1700–2100, `ANGLE` AUX2 900–1300, `HORIZON` AUX2 1300–1700, `FLIP OVER AFTER CRASH` (tortuga) AUX3 1700–2100, `BEEPER` AUX4 1700–2100, y sin modos huérfanos fuera de `MSP_BOXIDS`.
  - **B21 (Features y puertos):** `RX_SERIAL` activo, proveedor `CRSF` (valor 9), `UART3` = `RX` y `VCP` = `MSP`. Aviso ámbar esperado si `TELEMETRY` está apagada; **FAIL rojo** si `RX_MSP` está activo.
  - **B22 (Failsafe):** `DROP` con retardo `1.5 s`.
- [ ] **Firmware frente a la última versión (B03):** pulsa **Comprobar última versión** (solo consulta GitHub bajo demanda y guarda caché 24 h). Sin conexión debe mostrar el estado limpio **«No comprobado (sin conexión)»**. Con conexión debe distinguir actualización en la misma rama (`4.5.3 → 4.5.5`) del salto mayor (`2026.12.2`, API `1.46 → 1.49`) y ofrecer el enlace al Configurator oficial (Cometa no flashea nada).
- [ ] **Descarga de la caja negra (.bbl) por MSP v2:** con el dron desarmado y en MSP v2, pulsa **DESCARGAR CAJA NEGRA (.BBL)** en el bloque **Caja negra (flash)**. Confirma:
  - El sondeo en vivo queda en pausa durante la lectura y la barra avanza hasta el 100 % (en el Meteor75 Pro con el backup de fábrica: `1 269 760 B`).
  - Al finalizar aparece el sello **SHA-256 verificado** (comparado releyendo el `.bbl` desde disco) y el listado de cabeceras `H Product:` con offset, tamaño útil, `Log start datetime` (o «Sin RTC» si es `0000-01-01`) y `vbatref`.
  - Contrasta el SHA-256 con la copia de seguridad fuera del repo (`backup/SHA256SUMS`; recuerda que el adjunto de referencia tenía 2048 B extra de relleno `0xFF`). **Cometa nunca borra la flash.**
- [ ] **Reenumeración USB (~8 s):** en vivo, desenchufa el cable USB y vuelve a enchufarlo antes de 8 s (en Windows, incluso si cambia el número de `COM`). Cometa debe pasar a espera, reencontrar la controladora por `serial_hash` / VID:PID y reconectar automáticamente. Si no vuelve en 8 s, debe mostrar el aviso de desenchufar/DFU.
- [ ] **Puerto ocupado (COM exclusivo en Windows):** abre el Betaflight Configurator conectado al mismo puerto y pulsa **CONECTAR** en Cometa. Debe fallar al instante con el mensaje específico de **puerto ocupado** indicando cerrar el Configurator, sin quedarse colgado.

## Fuera del alcance (100 % solo lectura)

El banco USB de Cometa es exclusivamente de lectura por MSP (`link::ALLOWED`): nunca envía `MSP_SET_ARMING_DISABLED`, `MSP_DATAFLASH_ERASE`, `MSP_SET_MOTOR`, `MSP_SET_RAW_RC`, `MSP_ACC_CALIBRATION`, `MSP_REBOOT`, `MSP_EEPROM_WRITE` ni comandos CLI de escritura. Calibrar acelerómetro, borrar la flash, flashear firmware y probar motores siguen siendo tareas del Betaflight Configurator oficial. Cualquier prueba con batería o emisora se hace siempre con las hélices quitadas.
