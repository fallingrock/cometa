<div align="center">

<img src="docs/img/banner-es.jpg" alt="Cometa, estación de tierra de código abierto para drones" width="100%">

**Vídeo en directo, instrumentos de vuelo y mando en una sola ventana.**

[**Descargar para Windows**](https://github.com/josete734/cometa/releases/latest) · [Web](https://josete734.github.io/cometa/es/) · [Compatibilidad](#compatibilidad-de-drones) · [English](README.md)

</div>

Cometa es una estación de tierra de código abierto para PC con Windows y consolas portátiles como la Lenovo Legion Go. Reúne vídeo, telemetría, controles y registro de vuelo. Su arquitectura de drivers en Rust está pensada para varios ecosistemas de drones. La tabla indica qué conexiones están disponibles hoy.

<img src="docs/img/demo-poster.jpg" alt="Cabina simulada de Cometa sobre una vista aérea de una cresta caliza" width="100%">

_Cabina, Ajustes y Replay en Cometa. La demo usa telemetría simulada sobre la ortofoto PNOA del IGN, incluida en Cometa. [Ver el vídeo](https://josete734.github.io/cometa/es/#flight-deck) · [WebP animado](docs/img/demo.webp)._

**Novedades de la 0.12.0** — [Descargador de mapas WMS en 4K y 8K cosido (JPEG/PNG, zona visible, progreso cancelable, exportación PNG/JPEG y borrado), cartografía y minimapa HiDPI con mipmaps, nivel Casa (z15), respaldo vectorial offline en informes PDF, mejoras de Wi-Fi/BLE/UART y menús más claros](CHANGELOG.md#0120--2026-12-14). Desde la [0.9.0](CHANGELOG.md#090--2026-12-13), cualquier mando o radio en modo joystick puede pilotar Cometa tras configurarlo una vez con el asistente.

<img src="docs/img/demo-vuelo.jpg" alt="Vuelo simulado en Cometa 0.12.0: la cámara sobre la ortofoto de una dehesa con encinas y un camino de tierra, con el HUD de vuelo" width="100%">

_Vuelo simulado en Cometa 0.12.0: la cámara y la telemetría siguen a los sticks. Ortofoto: PNOA · IGN / CNIG · CC BY 4.0 scne.es._

## Compatibilidad de drones

| Dron o ecosistema | Estado en la app de Windows | Pruebas |
|---|---|---|
| **DJI Neo (primera generación)** | **Compatible y probado con hardware** | Conexión Bluetooth/Wi-Fi, vídeo en directo, telemetría, fotos y grabación comprobados en tierra. Los failsafes siguen pendientes de validar en vuelo. |
| **FPV con Betaflight (MSP)**, incluidos modelos BETAFPV con ese firmware | **En desarrollo** | Driver probado con una controladora simulada. La app aún no conecta por MSP y faltan pruebas por modelo. |
| **MAVLink (ArduPilot / PX4)** | **En desarrollo** | Driver probado con un vehículo simulado. La app aún no conecta por MAVLink. |
| **ExpressLRS (CRSF)** | **Conexión serie experimental** | Probada con un módulo simulado. Falta validar con hardware. |

[Consulta la guía de compatibilidad](docs/DRIVERS.md#estado-de-un-vistazo) para ver ejemplos de modelos, entradas de vídeo y alcance de las pruebas.

## La cabina

- **Vídeo en directo y HUD.** Rumbo, actitud, altitud, velocidad, GPS y batería sobre la imagen. Cometa decodifica vídeo HEVC compatible en la GPU y puede usar la CPU como alternativa.
- **Cámara y registro.** Guarda vídeo, fotos y telemetría CSV cuando el driver lo admite. **F4 → Misiones → Gráficas** dibuja altitud, batería y calidad del enlace de un registro guardado.
- **Arranque en SEGURO.** Cometa se abre en modo solo vídeo. El banco `--firefight` comprueba la lógica de los failsafes sin dron. Lee la [guía de seguridad](docs/primer-vuelo.md) antes de conectar hardware.
- **Cualquier mando o radio.** Los mandos XInput funcionan sin configurar nada. Otros mandos y las radios EdgeTX o Radiomaster en modo joystick por USB se configuran una vez con el asistente de **Mando** (F5), que guarda la asignación de cada mando.
- **Detección local.** Visión ejecuta modelos ONNX sobre el vídeo. Es experimental. Cometa no incluye modelos: descarga uno en la **Tienda de modelos** (F2) y activa Visión.

## Instalar o probar la demo

1. Descarga `cometa.exe` y `cometa.exe.sha256` de la [última versión](https://github.com/josete734/cometa/releases/latest).
2. Comprueba el SHA-256 y copia las DLL de FFmpeg junto al ejecutable. La [guía de instalación](docs/instalar.md) indica qué versión usar.
3. Ejecuta `cometa.exe --demo` para pilotar un dron simulado: la demo arranca en vuelo estacionario, mueves los sticks (o WASD y las flechas) para volar y **B** aterriza. También se entra desde el inicio con **Volar en simulador** o **F9**. No hace falta dron ni conexión Bluetooth.

Pulsa **F6** para abrir [**Ajustes**](docs/uso.md) y elige **Sistema**. En **Actualizaciones** puedes buscar nuevas versiones de Cometa y en **Acerca de** encontrarás la versión instalada y el diagnóstico.

## Documentación

| Guía | Contenido |
|---|---|
| [Instalación](docs/instalar.md) | Puesta en marcha, DLL, verificación y actualizaciones |
| [Compatibilidad y drivers](docs/DRIVERS.md) | Hardware probado, integraciones y enlaces experimentales |
| [Primer vuelo y seguridad](docs/primer-vuelo.md) | SEGURO, comprobaciones y banco de failsafes |
| [Uso](docs/uso.md) | Cabina, atajos, mando y ajustes |
| [Visión](docs/vision.md) · [Registro de modelos](docs/MODELO-REGISTRO.md) | Detección, avistamientos y modelos ONNX |
| [Arquitectura](docs/arquitectura.md) · [SITL](docs/SITL.md) | Crates, drivers y pruebas simuladas |
| [Preguntas frecuentes](docs/FAQ.md) | Diagnóstico de problemas comunes |
| [Contribuir](CONTRIBUTING.md#en-castellano) · [Seguridad](SECURITY.md#en-castellano) | Aportaciones y avisos de seguridad |
| [Novedades](CHANGELOG.md) · [Licencias](THIRD-PARTY.md) | Historial de cambios y licencias de terceros |

[GPL-3.0-only](LICENSE). Los pesos de los modelos llevan su propia licencia. Consulta su origen en el [registro de modelos](docs/MODELO-REGISTRO.md).
