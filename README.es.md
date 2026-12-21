<div align="center">

[English](README.md) · **Castellano** · [Català](README.ca.md)

<img src="crates/cometa/assets/grafito/Icono.svg" width="72" height="72" alt="">

# Cometa

**Estación de tierra de código abierto para Windows y Mac con Apple Silicon.**

[**Descargar para Windows**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/es/manual/) · [Demo](#prueba-cometa-sin-dron) · [Compatibilidad](#compatibilidad-de-drones)

[Novedades de la 1.13.4](CHANGELOG.md#1134--2026-12-21) · [Explorar la cabina](https://josete734.github.io/cometa/es/#flight-deck)

</div>

![Cabina de Cometa en el simulador con controles de vuelo a la izquierda, instrumentos al pie y cámara a la derecha](docs/img/grafito/cabina.webp)

*Cabina del simulador sin conexión. Cometa se inicia en el idioma de tu sistema.*

Recorre el encinar en el simulador, [revisa el vuelo de ejemplo en el minuto 03:14](#cómo-leer-el-registro-de-vuelo) y compara el relieve con la ortofoto. Puedes probar las tres cosas sin dron.

### Novedades de la 1.13.4

**Práctica del Meteor.** F9 → F7 → ELRS manual usa los ajustes del mando y el gas progresivo. Al centrar se conserva el gas. En ELRS real, mantener LB + RB durante 0,3 s pide desarmar. En vuelo provoca una caída. Comprueba el acuse de la controladora. Pendiente de validar en vuelo.

**Conexión y gas manual.** F1 abre el selector de cuatro enlaces. En BETAFPV, «Iniciar subida» habilita el ajuste manual desde el mínimo. Al centrar la palanca se conserva el gas. La altura sigue en manos del piloto. Los avisos ya no desplazan los menús.

### Novedades de la 1.13.2

**BETAFPV y RF-DETR.** El banco descarta las lecturas MSP antiguas. El control CRSF exige datos recientes del enlace. Si la detección en directo se ralentiza repetidamente, Cometa vuelve a probar DirectML antes de pasar a la CPU.

### Novedades de la 1.13.1

**Grafito 2.** Los avisos de vuelo dejan visible la telemetría y el botón de retorno muestra por qué está bloqueado. Selecciona un modelo para ver su ejemplo antes de descargarlo. En el mapa de práctica, la zona de búsqueda se amplía al editarla.

### Novedades de la 1.12.0

**Avisos de humo.** Una interrogación indica humo sin confirmar y el signo más identifica una pista persistente. Las cajas solapadas sobre la misma columna comparten voto. Tras el ajuste, los tres modelos probados en la Legion Go completaron el vídeo incluido sin avisos falsos de humo. La prueba no mide la precisión en vuelo. [Ensayo y limitaciones](docs/vision.md#ensayo-local-con-el-vídeo-incluido).

### Novedades de la 1.11.1

**RF-DETR Medium corre en DirectML.** La tienda reexporta RF-DETR Medium con `rfdetr` 1.13.3 (opset 17, mismas clases y salida `[1,300,6]`): en la Legion Go (Radeon 780M) pasa de fallar DirectML y caer a CPU (~1,7 fps con 2 hilos) a ~6,9 fps con DirectML (~145 ms por imagen a 640²), con las mismas detecciones. MegaDetector V6 MIT no cambia; la conversión nueva llega desde `models-2026.12.2`. [Notas de la 1.11.1](CHANGELOG.md#1111--2026-12-19) · [Receta de exportación](docs/model-exports.md).

### Novedades de la 1.3

**Amplía un punto concreto.** Haz la pinza en Misiones o en el Estudio de mapas. Con el trackpad se mantiene el punto bajo el cursor. En pantalla táctil se conserva el punto entre los dedos. [Ver el gesto](docs/img/grafito/map-zoom.gif).

**Elige un modelo para tus imágenes.** La [tienda](docs/vision.md) ofrece 21 pesos de 11 familias descargables, incluidos MegaDetector V6 MIT, RF-DETR Medium y modelos para humo, fauna y aves europeas. El experimento BAMBI original requiere un archivo local. Antes de salir sin conexión puedes verificar todos los pesos, incluidos los inactivos. [Ver el clasificador de aves](docs/img/grafito/model-store.gif).

[![Tienda de modelos con el tamaño de cada descarga o el número de variantes disponibles](docs/img/grafito/vision.webp)](docs/vision.md)

## Prueba Cometa sin dron

1. Ejecuta el [instalador de Windows](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) y abre Cometa desde Inicio. Para una copia portátil, [extrae el ZIP entero](docs/instalar.md). El archivo `cometa.exe` suelto es para el actualizador. Si el Neo deja de aparecer tras esa actualización solo del exe, instala el Setup completo o extrae el ZIP entero.

   En **Mac con Apple Silicon y macOS 14 o posterior**, descomprime el [ZIP para Mac](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip), arrastra `Cometa.app` a **Aplicaciones** o a `~/Applications` y ábrela allí. La app está firmada con Developer ID y Apple la ha notarizado. No necesitas Rust ni Homebrew.

2. Elige **Volar en simulador** en la pantalla de inicio o ejecuta `.\cometa.exe --demo` en PowerShell. El simulador arranca en vuelo estacionario y funciona sin conexión.
3. Pilota con **WASD** y las **flechas**, con un mando o con los controles de una Legion Go. **F8** cambia de vista, **Esc** pone la simulación en pausa y **F9** cierra la demo.

![Visor con el rumbo, la altitud, la velocidad, el minimapa y el botón Salir de la demo sobre el terreno simulado](docs/img/grafito/visor.webp)

**En la cabina** ves el vídeo en directo y la telemetría a la vez. Con una fuente compatible, la [grabación doble](docs/field-preview.md#hud-y-grabación-doble) guarda dos MP4, uno limpio y otro con los instrumentos superpuestos. En **F5** puedes configurar un mando o una emisora en modo joystick USB.

**Visión** es una función experimental que ejecuta modelos ONNX en tu equipo. En **F2 → Tienda de modelos** puedes descargar modelos para detectar fauna o delimitar copas de árboles en una foto aérea. La [guía de campo](docs/field-preview.md#comprobación-de-visión) explica cómo distinguir las anotaciones de la demo de las predicciones de un modelo.

**Ensayo local · desde la 1.5.0** · Ensaya Sígueme, Vigilar o Buscar en el simulador asistido. Prepara la maniobra en F10, confirma en el visor y pulsa Espacio para recuperar el control. Revísala en F4 antes de salir con F9. El ejercicio es local y no mueve equipos conectados. [Guía con capturas](docs/grafito-salida.md).

**Meteorología opt-in y Captura HDMI v2 · desde la 1.5.0** · En **F7 → Seguridad → Meteorología**, activa viento y visibilidad de Open-Meteo con tu posición redondeada (~1 km). Está apagada por defecto, usa modelos separados ICON-EU para viento y ECMWF IFS para cielo, avisa a 5/6 m/s y marca el límite Neo a 8 m/s; un segundo interruptor puede bloquear el despegue con datos frescos en el límite. La captura HDMI muestra su fase y formato negociado, rechaza 4K, limita la grabación a 30 fps, mantiene el MP4 abierto con un hueco breve y una fila `gap` en la cronología, avisa con menos de 1,9 GB libres y sigue cerrando en 2 s.

**Zonas UAS de ENAIRE y ubicación · desde la 1.5.0** · En **F7 → Zonas UAS**, muestra la caché de las capas geográficas de ENAIRE y comprueba tu posición. La comprobación es orientativa: Cometa no es el visor oficial. Ambos mapas añaden **Mi ubicación**, que prefiere el receptor GNSS, después la ubicación de Windows y por último un respaldo aproximado por IP. **Mayús+E** sigue siendo un ensayo ficticio y no abre un socket. Una publicación consentida, documentada aparte, se queda en `127.0.0.1`. [Probar el ensayo](docs/grafito-salida.md).

**Panel web local · desde la 1.7.0 · galería desde la 1.8.0** · En **F7 → Sistema → Panel web local**, activa el panel y ábrelo en el navegador. Está apagado por defecto y es solo lectura; la 1.8.0 añade galería de vídeos, fotos y avistamientos, comparador de vuelos y cabina en vivo; para el móvil elige **Red local** o **Tailscale** y empareja con el QR. [Guía del panel web](docs/PANEL-WEB.md).

## Cómo leer el registro de vuelo

[Revisa una grabación en Cometa 1.13.4](docs/flight-review.md#revisar-un-vuelo-grabado). Salta a un corte en la cronología, compara el vídeo con las lecturas y exporta subtítulos o un resumen JSON sin coordenadas.

[Descarga el registro de ejemplo](docs/examples/oaks.csv?raw=true) y ábrelo en **F4 → Historial → Abrir CSV…**. En **Gráficas**, busca el pico del minuto **3:14**. Habían pasado 74 ms desde el último dato de telemetría. En ese instante, el dron estaba a 26,8 m de altura y le quedaba un 74 % de batería.

![Gráficas de altitud, batería y enlace de un vuelo simulado de 4 min 32 s. El enlace muestra un pico justo antes de los 200 segundos.](docs/img/grafito/charts.webp)

Pulsa una gráfica y elige **Ver tabla** para inspeccionar la muestra más cercana. **Reproductor** conserva esa posición y te avisa si falta vídeo en ese tramo. Este ejemplo no tiene vídeo. Pulsa **Reproducir** para seguir la ruta y los datos de cada instante.

En **F4 → Historial** encontrarás el recorrido GPS y las fotos de cada misión guardada. Puedes revisar el vídeo junto con la telemetría en el reproductor, exportar un informe en PDF o llevarte la ruta a otra aplicación de mapas en formato GeoJSON.

### Comparar el terreno

Abre el Estudio de mapas con **Mayús+M**. Elige **Explorar → El Encinar · Simulador** y después **Comparar**. Selecciona la ortofoto en un lado y el relieve en el otro. Arrastra la división sobre la ruta. Ambas capas del ejemplo están incluidas. Para otras zonas, [prepara los mapas sin conexión](docs/field-preview.md#misiones-y-mapas-sin-conexión) mientras tengas internet.

![Ortofoto junto a las curvas de nivel con el mismo trazado e instante de reproducción](docs/img/grafito/map-compare.webp)

## Compatibilidad de drones

| Equipo o enlace | Qué se ha probado |
| --- | --- |
| **DJI Neo** (primera generación) | Con el dron real en tierra se probaron el emparejamiento, la conexión Wi-Fi, el vídeo, la telemetría, las fotos y la grabación. Falta validar la respuesta ante fallos en vuelo. |
| **Betaflight** (MSP), incluidas las controladoras BETAFPV compatibles | [Banco USB de solo lectura](docs/banco-usb.md) probado con datos grabados y una controladora simulada. El pilotaje por MSP no está disponible. |
| **MAVLink** (ArduPilot / PX4) y **DroneBridge** | Telemetría y subida de misión por UDP en fase experimental. Salir de SEGURO exige un perfil DroneBridge (`udpout:<ip>:14550`) o SITL, telemetría de vehículo, lista blanca y 0,25 s de neutro. No está validado en vuelo. La valla no entra en la 1.13.4. |
| **ExpressLRS** (CRSF) | Enlace serie experimental. Probado en banco sin hélices el 2026-12-18 con un Micro TX 1 W de BetaFPV por USB y un Meteor75 Pro P1 (enlace, telemetría y armado); sin validar en vuelo. |

Antes de conectar el equipo, consulta la [guía de compatibilidad](docs/DRIVERS.md#estado-de-un-vistazo) y las [comprobaciones previas](docs/primer-vuelo.md).

La interfaz se comprobó en el simulador. Queda pendiente la prueba de esta versión con mando físico, pantalla táctil y Legion Go.

<details>
<summary><strong>Un pequeño adelanto desde el taller</strong></summary>

También estamos desarrollando hardware propio para Cometa.

</details>

## Documentación

- [Instalación y actualizaciones](docs/instalar.md) · [Controles y ajustes](docs/uso.md) · [Guía de campo](docs/field-preview.md#guía-de-campo) · [Web](https://josete734.github.io/cometa/es/)
- [Registro](docs/LOGS.md) · [Modelos](docs/MODELOS.md) · [ADS-B](docs/ADSB.md) · [ENAIRE](docs/ENAIRE.md) · [Emisión](docs/EMISION.md) · [Voz](docs/VOZ.md)
- [Arquitectura](docs/arquitectura.md) · [Contribuir](CONTRIBUTING.md#en-castellano) · [Seguridad](SECURITY.md#en-castellano) · [Novedades](CHANGELOG.md)

Desde la [versión 1.0.1](CHANGELOG.md#101--2026-12-14), Cometa usa el idioma del sistema. En **F7 → Sistema → Idioma** puedes elegir entre siete idiomas o seleccionar **Sistema** para volver al modo automático.

<details>
<summary><strong>Compilar desde el código fuente</strong></summary>

Instala la versión estable de Rust, Clang y las bibliotecas de desarrollo de FFmpeg. Sigue la [guía de configuración](CONTRIBUTING.md#preparar-el-entorno) y ejecuta estos comandos desde la raíz del repositorio.

```sh
cargo test --workspace --locked
cargo run --release --locked -p cometa -- --demo
```

Las descargas de Windows y Mac incluyen FFmpeg y ONNX Runtime para CPU. La [guía de Mac](docs/macos.md#instalación-en-mac) explica cómo actualizar a mano y [compilar desde el código fuente](docs/macos.md#compilar-desde-el-código-fuente).

</details>

[GPL-3.0-only](LICENSE) · [Licencias de los modelos y créditos de terceros](THIRD-PARTY.md)

*Ruta y registro simulados. El mapa y el simulador usan ortofotos PNOA. Las curvas de nivel del mapa y el relieve del simulador proceden del MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) a través de [scne.es](https://www.scne.es/).*
