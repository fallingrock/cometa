<div align="center">

[English](README.md) · **Castellano** · [Català](README.ca.md)

![Cometa](docs/img/readme/cometa.svg)

**Estación de tierra de código abierto para Windows y Mac con Apple Silicon.**

[**Descargar para Windows**](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/es/manual/) · [Demo](#prueba-cometa-sin-dron) · [Compatibilidad](#compatibilidad-de-drones)

[Cometa 1.1.1 · Novedades](https://github.com/josete734/cometa/releases/tag/v1.1.1) · [Ver la demo de 24 segundos](https://josete734.github.io/cometa/es/#flight-deck)

</div>

![El Estudio de mapas con una ruta de 13 puntos sobre un encinar y el planificador de misiones abierto](docs/img/readme/map-studio-es.webp)

*Ruta del registro simulado sobre ortofoto PNOA · IGN / CNIG · CC BY 4.0 scne.es*

Los 13 puntos del mapa trazan una ruta de ejemplo por un encinar al norte de Madrid. Con Cometa puedes planificarla sobre la ortofoto, recorrer el mismo terreno en el simulador y [explorar el registro de vuelo simulado](#cómo-leer-el-registro-de-vuelo).

Abre el **Estudio de mapas** con **Mayús+M**. Guarda mapas para consultarlos sin conexión, compara dos capas con el deslizador y revisa el perfil de elevación antes de exportar la ruta en GPX o KML. En España puedes descargar ortofotos en 4K o unir cuatro teselas en una imagen de 8K.

## Prueba Cometa sin dron

1. Ejecuta el [instalador de Windows](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) y abre Cometa desde Inicio. Para una copia portátil, [extrae el ZIP entero](docs/instalar.md). El archivo `cometa.exe` suelto es para el actualizador.

   En **Mac con Apple Silicon y macOS 14 o posterior**, descomprime el [ZIP para Mac](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip), arrastra `Cometa.app` a **Aplicaciones** o a `~/Applications` y ábrela allí. La app está firmada con Developer ID y Apple la ha notarizado. No necesitas Rust ni Homebrew.

2. Elige **Volar en simulador** en la pantalla de inicio o ejecuta `.\cometa.exe --demo` en PowerShell. El simulador arranca en vuelo estacionario y funciona sin conexión.
3. Pilota con **WASD** y las **flechas**, con un mando o con los controles de una Legion Go. **F8** cambia de vista, **Esc** pone la simulación en pausa y **F9** cierra la demo.

![Cabina del simulador sobre el camino entre las encinas, con rumbo, altitud, velocidad y batería a la vista](docs/img/readme/simulator-es.webp)

**En la cabina** ves el vídeo en directo y la telemetría a la vez. Con una fuente compatible, la [grabación doble](docs/field-preview.md#hud-y-grabación-doble) guarda dos MP4, uno limpio y otro con los instrumentos superpuestos. En **F5** puedes configurar un mando o una emisora en modo joystick USB.

**Visión** es una función experimental que ejecuta modelos ONNX en tu equipo. En **F2 → Tienda de modelos** puedes descargar modelos para detectar fauna o delimitar copas de árboles en una foto aérea. La [guía de campo](docs/field-preview.md#comprobación-de-visión) explica cómo distinguir las anotaciones de la demo de las predicciones de un modelo.

## Cómo leer el registro de vuelo

[Revisa una grabación en Cometa 1.1.1](docs/flight-review.md#revisar-un-vuelo-grabado). Salta a un corte en la cronología, compara el vídeo con las lecturas y exporta subtítulos o un resumen JSON sin coordenadas.

[Descarga el registro de ejemplo](docs/examples/oaks.csv?raw=true) y ábrelo en **F4 → Gráficas → Abrir CSV**. Busca el pico del minuto **3:14**. Habían pasado 74 ms desde el último dato de telemetría. En ese instante, el dron estaba a 26,8 m de altura y le quedaba un 74 % de batería.

![Gráficas de altitud, batería y enlace de un vuelo simulado de 4 min 32 s. El enlace muestra un pico justo antes de los 200 segundos.](docs/img/readme/charts-es.webp)

Pulsa en cualquier gráfica para elegir el instante. **Reproductor** conserva esa posición y te avisa si falta vídeo en ese tramo. Este ejemplo no tiene vídeo. Pulsa **Reproducir** para ver cómo avanzan las tres curvas junto a los datos de cada instante.

En **F4 → Historial** encontrarás el recorrido GPS y las fotos de cada misión guardada. Puedes revisar el vídeo junto con la telemetría en el reproductor, exportar un informe en PDF o llevarte la ruta a otra aplicación de mapas en formato GeoJSON.

## Compatibilidad de drones

| Equipo o enlace | Qué se ha probado |
| --- | --- |
| **DJI Neo** (primera generación) | Con el dron real en tierra se probaron el emparejamiento, la conexión Wi-Fi, el vídeo, la telemetría, las fotos y la grabación. Falta validar la respuesta ante fallos en vuelo. |
| **Betaflight** (MSP) | [Banco USB de solo lectura](docs/banco-usb.md) probado con datos grabados y una controladora simulada. El pilotaje por MSP no está disponible. |
| **MAVLink** (ArduPilot / PX4) | Telemetría y transferencia de misiones por UDP en fase experimental, con un vehículo simulado. El pilotaje manual por este enlace está desactivado en Cometa. |
| **ExpressLRS** (CRSF) | Enlace serie experimental probado con un módulo simulado. Falta validarlo con hardware real. |

Antes de conectar el equipo, consulta la [guía de compatibilidad](docs/DRIVERS.md#estado-de-un-vistazo) y las [comprobaciones previas](docs/primer-vuelo.md).

<details>
<summary><strong>Un pequeño adelanto desde el taller</strong></summary>

También estamos desarrollando hardware propio para Cometa.

</details>

## Documentación

- [Instalación y actualizaciones](docs/instalar.md) · [Controles y ajustes](docs/uso.md) · [Guía de campo](docs/field-preview.md#guía-de-campo) · [Web](https://josete734.github.io/cometa/es/)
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

*Ruta y registro simulados. El mapa y el simulador usan ortofotos PNOA. Las curvas de nivel de la cabecera y el relieve del simulador proceden del MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) a través de [scne.es](https://www.scne.es/).*
