<div align="center">

[English](README.md) · [Castellano](README.es.md) · **Català**

![Cometa](docs/img/readme/cometa.svg)

**Estació de terra de codi obert per a Windows i Mac amb Apple Silicon.**

[**Baixa’l per a Windows**](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/es/manual/) · [Demo](#prova-el-cometa-sense-dron) · [Compatibilitat](#compatibilitat-dels-drons)

[Cometa 1.1.1 · Novetats](https://github.com/josete734/cometa/releases/tag/v1.1.1) · [Demo de 24 segons en castellà](https://josete734.github.io/cometa/es/#flight-deck)

</div>

![L’Estudi de mapes amb una ruta de 13 punts sobre un alzinar i el planificador de missions obert](docs/img/readme/map-studio-ca.webp)

*Ruta del registre simulat sobre ortofoto PNOA · IGN / CNIG · CC BY 4.0 scne.es*

Els 13 punts del mapa dibuixen una ruta d’exemple per un alzinar al nord de Madrid. Amb el Cometa pots planificar-la sobre l’ortofoto, recórrer el mateix terreny amb el simulador i [explorar el registre de vol simulat](#com-es-llegeix-el-registre-de-vol).

Obre l’**Estudi de mapes** amb **Maj+M**. Desa mapes per consultar-los sense connexió, compara dues capes amb el lliscador i revisa el perfil d’elevació abans d’exportar la ruta en GPX o KML. A Espanya pots baixar ortofotos en 4K o unir quatre tessel·les en una imatge de 8K.

## Prova el Cometa sense dron

1. Executa l’[instal·lador de Windows](https://github.com/josete734/cometa/releases/latest/download/Cometa-Setup-x64.exe) i obre el Cometa des d’Inici. Per fer servir la versió portàtil, [extreu el ZIP sencer](docs/instalar.md). El fitxer `cometa.exe` tot sol és per a l’actualitzador.

   En un **Mac amb Apple Silicon i macOS 14 o posterior**, descomprimeix el [ZIP per a Mac](https://github.com/josete734/cometa/releases/download/v1.1.1/Cometa-macOS-arm64.zip), arrossega `Cometa.app` a **Aplicacions** o a `~/Applications` i obre-la des d’allà. L’aplicació està signada amb Developer ID i Apple l’ha notaritzada. No cal instal·lar Rust ni Homebrew.

2. Tria **Volar en el simulador** a la pantalla d’inici o executa `.\cometa.exe --demo` al PowerShell. El simulador s’inicia en vol estacionari i funciona sense connexió.
3. Pilota amb **WASD** i les **fletxes**, amb un comandament o amb els controls d’una Legion Go. **F8** canvia la vista, **Esc** posa la simulació en pausa i **F9** tanca la demostració.

![Cabina del simulador sobre el camí entre les alzines, amb el rumb, l’altitud, la velocitat i la bateria a la vista](docs/img/readme/simulator-ca.webp)

**A la cabina** veus el vídeo en directe i la telemetria alhora. Amb una font compatible, l’[enregistrament doble](docs/field-preview.md#hud-y-grabación-doble) desa dos fitxers MP4, un de net i un altre amb els instruments superposats. A **F5** pots configurar un comandament o una emissora en mode de palanca de control USB.

**Visió** és una funció experimental que executa models ONNX al teu equip. A **F2 → Botiga de models** pots baixar models per detectar fauna o delimitar les capçades dels arbres en una foto aèria. La [guia de camp](docs/field-preview.md#comprobación-de-visión) explica com distingir les anotacions de la demostració de les prediccions d’un model.

## Com es llegeix el registre de vol

[Revisa una gravació al Cometa 1.1.1](docs/flight-review.md#revisar-un-vuelo-grabado). Ves a un tall de la cronologia, compara el vídeo amb les lectures i exporta subtítols o un resum JSON sense coordenades.

[Baixa el registre d’exemple](docs/examples/oaks.csv?raw=true) i obre’l a **F4 → Gràfics → Obrir CSV**. Busca el pic del minut **3:14**. Havien passat 74 ms des de l’última dada de telemetria. En aquell instant, el dron era a 26,8 m d’altitud i li quedava un 74 % de bateria.

![Gràfics d’altitud, bateria i enllaç d’un vol simulat de 4 min 32 s. L’enllaç mostra un pic just abans dels 200 segons.](docs/img/readme/charts-ca.webp)

Prem qualsevol gràfic per triar un instant. El **Reproductor** conserva la posició i indica si falta vídeo en aquell tram. L’exemple no té vídeo. Prem **Reprodueix** per seguir les tres corbes i les dades de cada instant.

A **F4 → Historial** trobaràs el recorregut GPS i les fotos de cada missió desada. Pots revisar el vídeo amb la telemetria al reproductor, exportar un informe en PDF o obrir la ruta en una altra aplicació de mapes en format GeoJSON.

## Compatibilitat dels drons

| Equip o enllaç | Què s’ha provat |
| --- | --- |
| **DJI Neo** (primera generació) | Amb el dron real a terra s’han provat l’aparellament, la connexió Wi-Fi, el vídeo, la telemetria, les fotos i l’enregistrament. Falta validar la resposta davant de fallades en vol. |
| **Betaflight** (MSP) | [Banc USB només de lectura](docs/banco-usb.md) provat amb dades enregistrades i una controladora simulada. El pilotatge per MSP no està disponible. |
| **MAVLink** (ArduPilot / PX4) | Telemetria i transferència de missions per UDP en fase experimental, amb un vehicle simulat. El pilotatge manual per aquest enllaç està desactivat al Cometa. |
| **ExpressLRS** (CRSF) | Enllaç sèrie experimental provat amb un mòdul simulat. Falta validar-lo amb maquinari real. |

Abans de connectar l’equip, consulta la [guia de compatibilitat](docs/DRIVERS.md#estado-de-un-vistazo) i les [comprovacions prèvies](docs/primer-vuelo.md).

<details>
<summary><strong>Un petit avanç des del taller</strong></summary>

També estem desenvolupant maquinari propi per al Cometa.

</details>

## Documentació

Les guies ampliades estan disponibles en [castellà](README.es.md#documentación) i [anglès](docs/en/README.md).

- [Instal·lació i actualitzacions](docs/instalar.md) · [Controls i ajustos](docs/uso.md) · [Guia de camp](docs/field-preview.md#guía-de-campo) · [Web](https://josete734.github.io/cometa/es/)
- [Arquitectura](docs/arquitectura.md) · [Com contribuir-hi](CONTRIBUTING.md#en-castellano) · [Seguretat](SECURITY.md#en-castellano) · [Novetats](CHANGELOG.md)

Des de la [versió 1.0.1](CHANGELOG.md#101--2026-12-14), el Cometa fa servir l’idioma del sistema. A **F7 → Sistema → Idioma** pots triar entre set idiomes o seleccionar **Sistema** per tornar al mode automàtic.

<details>
<summary><strong>Compilació a partir del codi font</strong></summary>

Instal·la la versió estable del Rust, el Clang i les biblioteques de desenvolupament de FFmpeg. Segueix la [guia de configuració](CONTRIBUTING.md#preparar-el-entorno) i executa aquestes ordres des de l’arrel del repositori.

```sh
cargo test --workspace --locked
cargo run --release --locked -p cometa -- --demo
```

Les descàrregues per a Windows i Mac inclouen FFmpeg i ONNX Runtime per a CPU. La [guia per a Mac](docs/macos.md#instalación-en-mac) explica com actualitzar l’aplicació manualment i [compilar-la a partir del codi font](docs/macos.md#compilar-desde-el-código-fuente).

</details>

[GPL-3.0-only](LICENSE) · [Llicències dels models i crèdits de tercers](THIRD-PARTY.md)

*Ruta i registre simulats. El mapa i el simulador fan servir ortofotos PNOA. Les corbes de nivell de la capçalera i el relleu del simulador provenen del MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) a través de [scne.es](https://www.scne.es/).*
