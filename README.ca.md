<div align="center">

[English](README.md) · [Castellano](README.es.md) · **Català**

<img src="crates/cometa/assets/grafito/Icono.svg" width="72" height="72" alt="">

# Cometa

**Estació de terra de codi obert per a Windows i Mac amb Apple Silicon.**

[**Baixa’l per a Windows**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) · [**Mac · Apple Silicon**](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip) · [Manual](https://josete734.github.io/cometa/es/manual/) · [Demo](#prova-el-cometa-sense-dron) · [Compatibilitat](#compatibilitat-dels-drons)

[Novetats de la 1.13.4](CHANGELOG.md#1134--2026-12-21) · [Explora la cabina en castellà](https://josete734.github.io/cometa/es/#flight-deck)

</div>

![Cabina del Cometa al simulador amb els controls de vol a l’esquerra, els instruments a baix i la càmera a la dreta](docs/img/grafito/cabina.webp)

*Cabina del simulador sense connexió. Les captures mostren la interfície en castellà. El Cometa s’obre en l’idioma del sistema.*

Recorre l’alzinar amb el simulador, [revisa el vol d’exemple al minut 03:14](#com-es-llegeix-el-registre-de-vol) i compara el relleu amb l’ortofoto. Pots provar les tres coses sense dron.

### Novetats de la 1.13.4

**Pràctica del Meteor.** F9 → F7 → ELRS manual fa servir els ajustos del comandament i el gas progressiu. El centre manté el gas. En ELRS real, prémer LB + RB durant 0,3 s demana desarmar. En vol provoca una caiguda. Comprova la confirmació de la controladora. Pendent de validar en vol.

**Connexió i gas manual.** F1 obre el selector de quatre enllaços. En BETAFPV, «Inicia la pujada» habilita el control manual des del mínim. En centrar la palanca es manté el gas. El pilot controla l’altura. Els avisos ja no desplacen els menús.

### Novetats de la 1.13.2

**BETAFPV i RF-DETR.** El banc descarta les lectures MSP antigues. El control CRSF exigeix dades recents de l’enllaç. Si la detecció en directe s’alenteix repetidament, Cometa torna a provar DirectML abans de passar a la CPU.

### Novetats de la 1.13.1

**Grafito 2.** Els avisos de vol deixen visible la telemetria i el botó de retorn indica per què està bloquejat. Selecciona un model per veure’n un exemple abans de baixar-lo. Al mapa de pràctica, la zona de cerca s’amplia quan l’edites.

### Novetats de la 1.12.0

**Avisos de fum.** Un interrogant indica fum sense confirmar i el signe més identifica una pista persistent. Els requadres superposats sobre una mateixa columna comparteixen vot. Després de l’ajust, els tres models provats a la Legion Go van completar el vídeo inclòs sense avisos falsos de fum. La prova no mesura la precisió en vol. [Assaig i limitacions](docs/vision.md#ensayo-local-con-el-vídeo-incluido) (castellà).

### Novetats de la 1.11.1

**RF-DETR Medium corre en DirectML.** La botiga reexporta RF-DETR Medium amb `rfdetr` 1.13.3 (opset 17, mateixes classes i sortida `[1,300,6]`): a la Legion Go (Radeon 780M) passa de fallar DirectML i caure a CPU (~1,7 fps amb 2 fils) a ~6,9 fps amb DirectML (~145 ms per imatge a 640²), amb les mateixes deteccions. MegaDetector V6 MIT no canvia; la conversió nova arriba des de `models-2026.12.2`. [Notes de la 1.11.1](CHANGELOG.md#1111--2026-12-19) · [Recepta d'exportació](docs/model-exports.md).

### Novetats de la 1.3

**Amplia un punt concret.** Fes el gest de pinça a Missions o a l’estudi de mapes. Amb el trackpad es manté el punt sota el cursor. A la pantalla tàctil es conserva el punt entre els dits. [Mira el gest](docs/img/grafito/map-zoom.gif).

**Tria un model per a les teves imatges.** La [botiga](docs/vision.md) ofereix 21 pesos d’11 famílies descarregables, inclosos MegaDetector V6 MIT, RF-DETR Medium i models per a fum, fauna i ocells europeus. L’experiment BAMBI original requereix un fitxer local. Abans de sortir sense connexió pots verificar tots els pesos, fins i tot els inactius. [Mira el classificador d’ocells](docs/img/grafito/model-store.gif).

[![Botiga de models amb la mida de cada descàrrega o el nombre de variants disponibles](docs/img/grafito/vision.webp)](docs/vision.md)

## Prova el Cometa sense dron

1. Executa l’[instal·lador de Windows](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe) i obre el Cometa des d’Inici. Per fer servir la versió portàtil, [extreu el ZIP sencer](docs/instalar.md). El fitxer `cometa.exe` tot sol és per a l’actualitzador. Si el Neo deixa d’aparèixer després d’aquesta actualització només de l’exe, instal·la el Setup complet o extreu el ZIP sencer.

   En un **Mac amb Apple Silicon i macOS 14 o posterior**, descomprimeix el [ZIP per a Mac](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip), arrossega `Cometa.app` a **Aplicacions** o a `~/Applications` i obre-la des d’allà. L’aplicació està signada amb Developer ID i Apple l’ha notaritzada. No cal instal·lar Rust ni Homebrew.

2. Tria **Volar en el simulador** a la pantalla d’inici o executa `.\cometa.exe --demo` al PowerShell. El simulador s’inicia en vol estacionari i funciona sense connexió.
3. Pilota amb **WASD** i les **fletxes**, amb un comandament o amb els controls d’una Legion Go. **F8** canvia la vista, **Esc** posa la simulació en pausa i **F9** tanca la demostració.

![Visor amb el rumb, l’altitud, la velocitat, el minimapa i el botó de sortida sobre el terreny simulat](docs/img/grafito/visor.webp)

**A la cabina** veus el vídeo en directe i la telemetria alhora. Amb una font compatible, l’[enregistrament doble](docs/field-preview.md#hud-y-grabación-doble) desa dos fitxers MP4, un de net i un altre amb els instruments superposats. A **F5** pots configurar un comandament o una emissora en mode de palanca de control USB.

**Visió** és una funció experimental que executa models ONNX al teu equip. A **F2 → Botiga de models** pots baixar models per detectar fauna o delimitar les capçades dels arbres en una foto aèria. La [guia de camp](docs/field-preview.md#comprobación-de-visión) explica com distingir les anotacions de la demostració de les prediccions d’un model.

**Assaig local · des de la 1.5.0** · Practica el seguiment, la vigilància o la cerca al simulador assistit. Prepara la maniobra amb F10, confirma-la al visor i prem Espai per recuperar el control. Revisa-la amb F4 abans de sortir amb F9. L’exercici és local i no mou cap dron connectat. [Guia amb captures en castellà](docs/grafito-salida.md).

**Meteorologia opt-in i Captura HDMI v2 · des de la 1.5.0** · A **F7 → Seguretat → Meteorologia**, activa vent i visibilitat d'Open-Meteo amb la teva posició arrodonida (~1 km). Està apagada per defecte, usa models separats ICON-EU per al vent i ECMWF IFS per al cel, avisa a 5/6 m/s i marca el límit del Neo a 8 m/s; un segon interruptor pot bloquejar l'enlairament amb dades fresques al límit. La captura HDMI mostra la seva fase i format negociat, rebutja 4K, limita l'enregistrament a 30 fps, manté obert el MP4 amb un buit breu i una fila `gap` a la cronologia, avisa amb menys de 1,9 GB lliures i continua tancant en 2 s.

**Zones UAS d'ENAIRE i ubicació · des de la 1.5.0** · A **F7 → Zones UAS**, mostra la memòria cau de les capes geogràfiques d'ENAIRE i comprova la teva posició. La comprovació és orientativa: el Cometa no és el visor oficial. Els dos mapes afegeixen **La meva ubicació**, que prefereix el receptor GNSS, després la ubicació de Windows i finalment un respatller aproximat per IP. **Maj+E** continua sent un assaig fictici i no obre cap sòcol. Una publicació consentida, documentada a part, es queda a `127.0.0.1`. [Prova l’assaig](docs/grafito-salida.md).

**Panel web local · des de la 1.7.0 · galeria des de la 1.8.0** · A **F7 → Sistema → Panel web local**, activa el panell i obre’l al navegador. Està apagat per defecte i és només lectura; la 1.8.0 afegeix galeria de vídeos, fotos i albiraments, comparador de vols i cabina en vivo; per al mòbil tria **Red local** o **Tailscale** i emparella amb el QR. [Guia del panell web](docs/PANEL-WEB.md).

## Com es llegeix el registre de vol

[Revisa una gravació al Cometa 1.13.4](docs/flight-review.md#revisar-un-vuelo-grabado). Ves a un tall de la cronologia, compara el vídeo amb les lectures i exporta subtítols o un resum JSON sense coordenades.

[Baixa el registre d’exemple](docs/examples/oaks.csv?raw=true) i obre’l a **F4 → Historial → Obrir CSV…**. A **Gràfics**, busca el pic del minut **3:14**. Havien passat 74 ms des de l’última dada de telemetria. En aquell instant, el dron era a 26,8 m d’altitud i li quedava un 74 % de bateria.

![Gràfics d’altitud, bateria i enllaç d’un vol simulat de 4 min 32 s. L’enllaç mostra un pic just abans dels 200 segons.](docs/img/grafito/charts.webp)

Prem un gràfic i tria **Veure taula** per consultar la mostra més propera. El **Reproductor** conserva la posició i indica si falta vídeo en aquell tram. L’exemple no té vídeo. Prem **Reprodueix** per seguir la ruta i les dades de cada instant.

A **F4 → Historial** trobaràs el recorregut GPS i les fotos de cada missió desada. Pots revisar el vídeo amb la telemetria al reproductor, exportar un informe en PDF o obrir la ruta en una altra aplicació de mapes en format GeoJSON.

### Compara el terreny

Obre l’Estudi de mapes amb **Maj+M**. Tria **Explorar → El Encinar · Simulador** i després **Comparar**. Selecciona l’ortofoto en un costat i el relleu a l’altre. Arrossega la divisió sobre la ruta. Les dues capes de l’exemple estan incloses. Per a altres zones, [prepara els mapes sense connexió](docs/field-preview.md#misiones-y-mapas-sin-conexión) mentre tinguis internet.

![Ortofoto al costat de les corbes de nivell amb el mateix traçat i instant de reproducció](docs/img/grafito/map-compare.webp)

## Compatibilitat dels drons

| Equip o enllaç | Què s’ha provat |
| --- | --- |
| **DJI Neo** (primera generació) | Amb el dron real a terra s’han provat l’aparellament, la connexió Wi-Fi, el vídeo, la telemetria, les fotos i l’enregistrament. Falta validar la resposta davant de fallades en vol. |
| **Betaflight** (MSP), incloses les controladores BETAFPV compatibles | [Banc USB només de lectura](docs/banco-usb.md) provat amb dades enregistrades i una controladora simulada. El pilotatge per MSP no està disponible. |
| **MAVLink** (ArduPilot / PX4) i **DroneBridge** | Telemetria i pujada de missió per UDP en fase experimental. Sortir de SEGUR exigeix un perfil DroneBridge (`udpout:<ip>:14550`) o SITL, telemetria de vehicle, llista blanca i 0,25 s de neutre. No està validat en vol. La tanca no entra a la 1.13.4. |
| **ExpressLRS** (CRSF) | Enllaç sèrie experimental. Provat en banc sense hèlixs el 2026-12-18 amb un Micro TX 1 W de BetaFPV per USB i un Meteor75 Pro P1 (enllaç, telemetria i armat); sense validar en vol. |

Abans de connectar l’equip, consulta la [guia de compatibilitat](docs/DRIVERS.md#estado-de-un-vistazo) i les [comprovacions prèvies](docs/primer-vuelo.md).

La interfície s’ha comprovat al simulador. Queda pendent la prova d’aquesta versió amb comandament físic, pantalla tàctil i Legion Go.

<details>
<summary><strong>Un petit avanç des del taller</strong></summary>

També estem desenvolupant maquinari propi per al Cometa.

</details>

## Documentació

Les guies ampliades estan disponibles en [castellà](README.es.md#documentación) i [anglès](docs/en/README.md).

- [Instal·lació i actualitzacions](docs/instalar.md) · [Controls i ajustos](docs/uso.md) · [Guia de camp](docs/field-preview.md#guía-de-campo) · [Web](https://josete734.github.io/cometa/es/)
- [Registre](docs/LOGS.md) · [Models](docs/MODELOS.md) · [ADS-B](docs/ADSB.md) · [ENAIRE](docs/ENAIRE.md) · [Emissió](docs/EMISION.md) · [Veu](docs/VOZ.md)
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

*Ruta i registre simulats. El mapa i el simulador fan servir ortofotos PNOA. Les corbes de nivell del mapa i el relleu del simulador provenen del MDT05. IGN/CNIG · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) a través de [scne.es](https://www.scne.es/).*
