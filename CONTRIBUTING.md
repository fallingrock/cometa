# Contributing to Cometa

[En castellano](#en-castellano)

Cometa has two Rust crates and a web interface. `crates/core` contains the drivers, flight engine, video and detection code. `crates/cometa` is the app: its window, its state and every decision. `ui` is the page that window shows (Preact, TypeScript and Tailwind). The built page is committed, so you only need Node to change it. [How the interface works](docs/interfaz.md) (in Spanish).

## Set up and check a change

Install stable Rust, rustfmt, Clippy, the FFmpeg development libraries and Clang. Use the shared FFmpeg build pinned in the [Windows workflow](.github/workflows/build-artifact.yml) on Windows. Set `FFMPEG_DIR` and `LIBCLANG_PATH` to your local installations. On macOS, install FFmpeg and pkg-config with Homebrew.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -X utf8 -B scripts/verify_flight_review.py
cargo run -p cometa --release -- --demo
```

If you touch `ui/`, with Node 24 and pnpm:

```sh
cd ui && pnpm install --frozen-lockfile
pnpm check && pnpm test && pnpm build   # commit crates/cometa/assets/ui too
pnpm screens                            # every screen, seven languages, three sizes; needs Chrome
```

The [offline flight check](docs/flight-review.md#run-the-automated-check) needs Python 3, FFprobe
and FFmpeg with libx264 and libx265. On Windows use `py -3` instead of `python3`.

In the PR, explain the behavior that changes and how you tested it. If you change a driver or flight logic, describe the simulated or bench tests and the affected models. Keep real credentials, flight positions and device identifiers out of public logs and captures. Send flight-safety and security reports through the [private reporting channel](SECURITY.md).

Versioning follows SemVer. Patch releases contain only fixes, documentation or packaging without new user-visible features; minor releases add backwards-compatible features; major releases break compatibility. Batch changes into one stable release instead of tagging every small fix: keep work under `Unreleased`, use alpha/beta/rc tags internally (the updater ignores them) and never renumber or reuse a published tag.

Use English for code and commit messages. Put English first in public docs, with links to their Spanish counterparts. Keep in-app labels in Spanish until the interface supports language selection.

## En castellano

Gracias por querer mejorar Cometa. Esta guía explica cómo preparar el entorno, qué comprobaciones debe pasar un cambio, qué reglas aplican al código de vuelo y cómo se publica una versión.

Cometa controla un dron real. Un fallo en el código de vuelo no es solo un fallo de software: puede estrellar un aparato. Por eso las reglas de seguridad de este documento tienen prioridad sobre cualquier otra consideración (plazos, comodidad, estilo).

## Estructura del proyecto

Workspace de Rust con dos crates:

- `crates/core` (`cometa-core`): protocolo, motor de sesión, drivers, vídeo y detección. Sin interfaz.
- `crates/cometa`: el binario `cometa`: la ventana, el estado y todas las decisiones.

La interfaz es una página web (`ui/`, Preact con TypeScript y Tailwind) que esa ventana enseña y que va dentro del ejecutable. Está compilada en el repositorio: solo necesitas Node 24 y pnpm si vas a cambiarla. Cómo funciona y cómo se prueba: [docs/interfaz.md](docs/interfaz.md).

El motor del DJI Neo vive en `crates/core/src/drivers/neo.rs`; su banco de failsafes, en `drivers/neo_firefight.rs`. Más detalle en [docs/arquitectura.md](docs/arquitectura.md).

## Preparar el entorno

La versión de Rust está fijada en `rust-toolchain.toml` y la leen cargo y el CI; con [rustup](https://rustup.rs) se instala sola (con `rustfmt` y `clippy`) la primera vez que ejecutas `cargo`. Para subirla, cambia ese archivo y corrige los avisos nuevos de clippy en el mismo cambio.

La compilación por defecto enlaza FFmpeg (feature `ffmpeg`, crate `ffmpeg-next` 9.1), que necesita las cabeceras de FFmpeg y `libclang` (bindgen).

### Windows

Es la plataforma de destino y la única de la que salen binarios de release.

1. Descarga la build FFmpeg 9.1 `win64-gpl-shared` de BtbN y descomprímela.
2. Instala LLVM (para `libclang`).
3. Define las variables de entorno y añade el `bin` de FFmpeg al `PATH`:
   - `FFMPEG_DIR`: carpeta de FFmpeg.
   - `LIBCLANG_PATH`: p. ej. `C:\Program Files\LLVM\bin`.
4. Para ejecutar, las DLL de FFmpeg deben estar junto al `.exe`.

La versión exacta y el SHA-256 que usa el CI están en `.github/workflows/build-artifact.yml`.

### macOS

```sh
brew install ffmpeg pkg-config
cargo build --release
./target/release/cometa --demo
```

### Linux

Instala los paquetes de desarrollo de FFmpeg, `pkg-config` y `libclang` de tu distribución. Linux no se ha probado: puede requerir paquetes adicionales (p. ej. D-Bus para BLE) y WebKitGTK para la ventana. El Wi-Fi automático hacia el dron no está soportado (hay que usar `--no-wifi` y conectar a mano), y varias piezas son solo de Windows: BLE por WinRT, HID de la Legion Go, lectura de credenciales por USB y decodificación D3D11VA.

### Sin FFmpeg

Para tocar partes que no dependen del vídeo compila sin FFmpeg con `-p cometa-core --no-default-features` (el binario `cometa` siempre arrastra la feature por defecto de core). El decodificador pasa a ser `NullDecoder`. Solo el paso 3 de `scripts/verify.sh` es una variante real sin FFmpeg.

### Probar sin dron

`cometa --demo` arranca una sesión simulada (telemetría sintética, patrón de vídeo o un fichero en bucle con `COMETA_DEMO_VIDEO`). Es la forma normal de revisar la interfaz sin hardware. La demo no valida el decodificador HEVC real.

En builds de release de Windows el exe es de subsistema GUI: ninguna salida por consola (`--version`, `--selftest`, `--firefight`, `--help`, `--usb`, `--headless`) aparece si no se redirige.

## Comprobaciones antes de abrir un PR

Antes de abrir un PR ejecuta en local las mismas comprobaciones que el CI de release (que solo corre al subir una etiqueta, no en los PR); un PR con alguna en rojo no se fusionará:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -X utf8 -B scripts/verify_flight_review.py
```

La [prueba de vuelo sin conexión](docs/flight-review.md#ejecutar-la-prueba-automática) requiere Python 3, FFprobe
y FFmpeg con libx264 y libx265. En Windows usa `py -3` en lugar de `python3`.

Sin warnings de clippy: se corrigen, no se silencian con `#[allow]` salvo con una razón escrita en el código.

`scripts/verify.sh` comprueba formato, clippy y pruebas con dependencias bloqueadas, también en el núcleo sin FFmpeg. En Mac ejecuta además la compilación optimizada, el diagnóstico y una demo con captura en un perfil temporal.

Notas:

- No fijes en la documentación un número exacto de tests: cambia con cada versión y con los `cfg`. La [guía de arquitectura](docs/arquitectura.md) recoge los comandos para obtener el recuento en cada plataforma.
- Cada paquete enlaza un solo ejecutable de integración. Al añadir `tests/ejemplo.rs`, registra `mod ejemplo;` en su `tests/main.rs`. Para ejecutar solo un módulo, usa `cargo test --locked -p cometa-core --test integration crsf_sim::`. Con `--exact`, incluye el prefijo del módulo.
- Los perfiles de desarrollo y pruebas conservan archivo y línea en las trazas. Para inspeccionar variables con LLDB, ejecuta `CARGO_PROFILE_DEV_DEBUG=full cargo build -p cometa` o `CARGO_PROFILE_TEST_DEBUG=full cargo test --workspace --no-run`. Esto genera otra variante de compilación.
- Algunos tests dependen de la plataforma o requieren FFmpeg. Si tu cambio toca código bajo `cfg`, comprueba que compila en las variantes afectadas.
- El banco de failsafes también corre como test: `cometa --firefight` ejecuta 5 casos (enlace, batería, mando, vídeo, geocerca) contra el motor real del Neo, sin dron ni Wi-Fi, y sale con 0 si todo pasa y con 1 si algo falla.

## Código y estilo

- Código, identificadores, comentarios técnicos y mensajes de commit, en inglés.
- Texto que ve el usuario (interfaz, avisos, toasts, mensajes de error de cara al piloto), en español, con acentos correctos y el tono sobrio del resto de la app.
- El producto se llama **Cometa**. `cometa-rs` solo aparece donde ya es un identificador (la carpeta de datos `%LOCALAPPDATA%\cometa-rs` o `~/.cometa-rs`, también `Documentos\cometa-rs`, y el `app_id`). No lo uses en prosa ni en la interfaz.
- Formato: `cargo fmt`. Sin dependencias nuevas sin discutirlo antes en el PR: cada una amplía la superficie de licencias (ver [THIRD-PARTY.md](THIRD-PARTY.md)).
- Prefiere cambios pequeños y enfocados. Un PR que mezcla refactor y cambio de comportamiento en el motor de vuelo es difícil de revisar y se pedirá que se divida.
- Nada de datos personales en el repositorio: rutas de usuario, nombres de red Wi-Fi, claves, coordenadas reales ni capturas con ellos. El repo es público.

### Commits

Formato `tipo(ámbito): descripción`, en inglés, en imperativo y sin punto final:

```
fix(neo): clear land_hold when the link is lost
feat(ui): show model count on the vision rail
docs(contributing): describe the release process
test(firefight): cover geofence cancel by throttle
```

Tipos habituales: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`. El ámbito es el módulo o área (`neo`, `crsf`, `ui`, `video`, `detect`, `update`…).

## Reglas para código crítico de seguridad

Se consideran críticos: el motor de sesión del Neo y los demás drivers (`crates/core/src/drivers/`), la lógica de puertas de despegue (`crates/cometa/src/format.rs` y `crates/core/src/drivers/neo.rs`), el mando y sus interbloqueos, el actualizador y todo lo que decide qué se envía al dron.

1. **No debilites un failsafe.** No se relajan umbrales, no se quitan comprobaciones y no se añaden atajos que salten una puerta (SEGURO, neutral de sticks, GPS, batería, enlace) sin una justificación técnica en el PR y la aprobación explícita del mantenedor. Si dudas, el comportamiento seguro es negarse a actuar.
2. **SEGURO sigue siendo el estado de arranque.** Cometa siempre arranca sin enviar sticks al dron, en cualquier modo de conexión, y el estado no se recuerda entre sesiones. La única excepción es `--demo`, que no tiene dron. El flag `--dry` no tiene efecto y no debe pasar a tenerlo como forma de saltarse SEGURO. Tampoco se persisten ajustes que permitan despegar en condiciones degradadas (el vuelo sin GPS es solo de sesión y exige confirmación cada vez).
3. **Todo cambio en lógica de vuelo lleva tests.** Eso incluye: cálculo de sticks, puertas de despegue, aterrizaje automático, enlace perdido, batería, geocerca, interbloqueo de neutral y gestión del mando. Si el cambio altera un comportamiento de failsafe, añade o actualiza el caso correspondiente de `neo_firefight.rs` y comprueba que `cometa --firefight` sigue pasando.
4. **Distingue lo verificado de lo que no.** Según el mantenedor (ver [docs/primer-vuelo.md](docs/primer-vuelo.md)), hoy solo el DJI Neo está verificado en banca con el dron en el suelo; el descenso automático y ATERRIZAR YA solo se han probado en el banco simulado y en tests de loopback, no en vuelo. ELRS/CRSF solo se ha probado en banco, sin hélices (2026-12-18), no en vuelo. No escribas en código, interfaz ni documentación que algo está "probado en vuelo" si no lo está. Los textos de la interfaz deben seguir siendo honestos (por ejemplo, el aviso de que el dron "aplicará su propia acción (sin verificar)" en pérdida de enlace).
5. **No prometas aterrizajes garantizados.** El descenso automático es un stick de gas mínimo sostenido (máximo 15 s), cancelable por el piloto, no una orden de aterrizaje del dron.
6. **Hilos y bloqueos.** El lazo de sesión no debe bloquearse en E/S de disco, red ni UI. Las escrituras lentas van en hilos aparte.
7. **Los fallos de un componente opcional degradan, no tumban.** La detección, el asistente, el actualizador o la grabación no pueden interrumpir el vuelo ni el enlace.
8. **La detección y el asistente informan, nunca vuelan.** No añadas rutas por las que la visión o el LLM puedan enviar órdenes al dron.
9. **Pruebas en el mundo real.** Si tu cambio afecta a qué se envía por el aire, indica en el PR cómo lo has probado (banco, simulador, dron en el suelo) y qué no has podido probar. Nadie debería depender de un cambio de vuelo que solo se ha compilado.

## Proponer un driver nuevo

Los drivers viven en `crates/core/src/drivers/` y implementan los rasgos `DroneDriver` y `DriverSession` de `crates/core/src/driver.rs`, con sus `Capabilities` declaradas con honestidad (telemetría, sticks, comandos, vídeo, RTH, gimbal, grabación).

Estado actual, para que sepas de dónde partes:

- **DJI Neo**: el único en el camino real de vuelo. El controlador crea su sesión directamente.
- **ELRS/CRSF**: conectable desde CONEXIÓN, probado en banco sin hélices pero no en vuelo, sin despegue/aterrizaje por comando (L/F solo bloquean el gas al mínimo), sin vídeo ni RTH.
- **Betaflight (MSP)** dispone de un banco USB de solo lectura, sin pilotaje. **MAVLink** consulta telemetría, transfiere misiones y, con un perfil DroneBridge o SITL y telemetría de vehículo, permite quitar SEGURO y pilotar con los sticks tras 0,25 s de neutro. Ambos se prueban en simulación y ninguno está validado en vuelo. Consulta [los límites de cada conexión](docs/DRIVERS.md).

Para proponer un driver, abre primero un issue con:

1. Qué aparato o protocolo cubre y cómo se conecta (USB serie, UDP, Wi-Fi…).
2. Qué capacidades tendría y cuáles no.
3. Cómo lo vas a probar: simulador, banco o hardware real, y quién lo tiene.
4. Cómo respeta SEGURO, el interbloqueo de neutral y los failsafes del resto de drivers.

Requisitos mínimos para aceptar un driver:

- Que respete SEGURO: en SEGURO, los ejes van al centro y no se arma ni se despega.
- Que implemente `set_dry`, `set_gain` y `set_safety` del rasgo `DriverSession`. Hoy Neo, ELRS/CRSF, Betaflight y MAVLink sobrescriben `set_dry` y `set_gain`, y `set_safety` solo Neo y MAVLink; los valores por defecto del rasgo no hacen nada, y eso no es aceptable para un driver que se conecte a la interfaz.
- Tests contra un simulador o un mock, incluido el caso de módulo mudo o enlace perdido y el de SEGURO.
- Documentar en [docs/DRIVERS.md](docs/DRIVERS.md) qué está verificado y qué no. Las pruebas con hardware real se indican como tales; sin ellas, el driver se publica marcado como "sin verificar".
- La entrada de CONEXIÓN no se activa hasta que haya una prueba en banco descrita en el PR.

## Visión y modelos

Los pesos de modelos no se suben al repositorio (solo se versiona `models/manifest.json`; comprueba con `git status` que no añades ficheros `.onnx`). Las licencias de los pesos son independientes de la de Cometa: indica la licencia de cualquier modelo que propongas y actualiza [THIRD-PARTY.md](THIRD-PARTY.md). Hay más contexto en [docs/vision.md](docs/vision.md) y [docs/MODELO-REGISTRO.md](docs/MODELO-REGISTRO.md).

## Documentación

- El código manda. Si un documento contradice al código, se corrige el documento.
- Si cambias algo visible para el usuario, actualiza la documentación afectada y la sección de la versión en curso de [CHANGELOG.md](CHANGELOG.md) (la primera debe coincidir con la versión de `Cargo.toml`; un test lo comprueba). El CHANGELOG se incrusta en el ejecutable y se muestra en **Ajustes › Sistema › Acerca de**.
- Las capturas van en `docs/img/`.

### Numeración de versiones

Usa SemVer (`MAYOR.MENOR.PARCHE`): un parche solo corrige fallos, documentación o empaquetado sin funciones nuevas; una versión menor añade funciones compatibles; una mayor rompe compatibilidad. No publiques varias estables el mismo día ni etiquetes cada corrección pequeña: acumula los cambios en `Unreleased`, reserva `alpha`, `beta` y `rc` para pruebas internas (el actualizador ignora las versiones preliminares) y corta una estable cuando haya un bloque probado. Las etiquetas publicadas no se renumeran, reutilizan ni mueven.

## Proceso de release

1. Actualiza la versión del workspace en `Cargo.toml`, las dos entradas de Cometa en `Cargo.lock`, las instrucciones para Mac y la sección `## [X.Y.Z]` de [CHANGELOG.md](CHANGELOG.md). De esa sección salen las notas de GitHub.
2. Prueba la rama `release/X.Y.Z` con `scripts/verify.sh` y la CI de Windows y Mac. Ejecuta `python3 scripts/verify_release.py --check-branch release/X.Y.Z` para comprobar que la versión de la rama coincide con Cargo, las notas y la guía de Mac. El flujo manual `build-artifact` permite ensayar el instalador, el ZIP y el EXE de Windows sin usar la clave. En Mac prueba una instalación limpia y la actualización sobre una copia de la versión anterior.
3. Etiqueta el commit verificado como `vX.Y.Z`. El flujo `release.yml` comprueba la compilación de ambas plataformas, la versión, el contenido del ZIP y el arranque en un perfil limpio. En Windows instala, repara y desinstala Cometa en una máquina temporal. Después, un trabajo separado firma las tres sumas con Ed25519 y verifica las firmas. El último trabajo crea un borrador en GitHub. Las etiquetas de prueba con sufijos no son versiones estables.
4. Descarga los nueve archivos del borrador a una carpeta vacía y ejecuta `python3 scripts/verify_release.py dist` en el checkout de esa etiqueta con OpenSSL 3 o posterior. Ensaya `COMETA_UPDATE_PROBE="$PWD/dist" cargo test --locked -p cometa-core --lib verify_release_and_rehearse_swap -- --ignored`. Prueba el instalador con una cuenta estándar de Windows, el ZIP en una carpeta nueva y el EXE con las bibliotecas de la versión anterior. Comprueba los datos del perfil y la recuperación antes de publicar.
5. Tras validar el borrador, publícalo como última versión, actualiza la rama principal y comprueba la web, la descarga pública y el canal de actualizaciones. Conserva los archivos y etiquetas publicados. Si hay una regresión, restaura la distribución anterior y corrige con una versión superior.

El ZIP y el instalador de Windows contienen FFmpeg y ONNX Runtime para CPU. Los modelos se descargan a petición. El actualizador integrado solo sustituye `cometa.exe` y está bloqueado mientras el dron está conectado. Si las bibliotecas anteriores no sirven, detén la publicación hasta ofrecer una migración compatible.

### Distribución para Mac

Usa un Mac con Apple Silicon, Xcode completo con la cuenta del equipo iniciada, una identidad **Developer ID Application** válida y las herramientas de [compilación local](docs/macos.md#compilar-desde-el-código-fuente). Revisa la etiqueta antes de compilar. Selecciona la huella de 40 caracteres de la identidad en `security find-identity -v -p codesigning` y asígnala a `COMETA_SIGN_IDENTITY` en la sesión local. Mantén las claves privadas en el llavero.

1. Ejecuta `bash scripts/macos/distribute.sh archive vX.Y.Z`. El proceso compila la etiqueta con FFmpeg 9.1 para macOS 14, añade sus fuentes y licencias, firma los componentes y prueba la app en un perfil temporal.
2. Revisa `target/distribution/vX.Y.Z/Cometa.xcarchive`. Ejecuta `bash scripts/macos/distribute.sh submit vX.Y.Z` para enviarlo a notarización mediante Xcode.
3. Ejecuta `bash scripts/macos/distribute.sh package vX.Y.Z`. Si Apple sigue procesando el envío, conserva el archivo y repite solo este paso cuando termine. El script comprueba el justificante de Apple, Gatekeeper y el autodiagnóstico de la copia extraída.
4. Añade únicamente `Cometa-macOS-arm64.zip` y su `.sha256` al borrador, fuera de la carpeta de verificación de Windows. Comprueba la descarga, sustituye los enlaces de Mac en los README, las guías y la web, y actualiza las notas del lanzamiento.

### Paquete de Windows

Desde la 1.1.1, para generar `Cometa-Setup-x64.exe` tras preparar el ZIP, ejecuta `python scripts/windows-portable.py --build-installer "RUTA\ISCC.exe"` en Windows. El flujo fija la descarga y el SHA-256 de [Inno Setup 7.1.1 x64](https://github.com/microsoft/winget-pkgs/blob/master/manifests/j/JRSoftware/InnoSetup/7/7.1.1/JRSoftware.InnoSetup.7.installer.yaml). El instalador usa `%LOCALAPPDATA%\Programs\Cometa` y crea el acceso en Inicio para el usuario actual. Reserva `--test-installer` para el ejecutor desechable de Actions, donde se comprueban también el registro y la conservación de archivos de usuario. Las firmas Ed25519 de las sumas son independientes de Authenticode.

### Ensayar una actualización antes de firmarla

En Windows, prepara el ZIP con `python scripts/windows-portable.py`. En el mismo checkout ejecuta `python scripts/windows-portable.py --check-upgrade-from RUTA_AL_ZIP_ESTABLE`. El ensayo comprueba la huella del ZIP oficial antes de extraerlo, inicia la estable, cambia solo el EXE por el de `dist` y restaura la estable en una carpeta temporal. Verifica los tres arranques, las bibliotecas, los ajustes de prueba y la integridad de la carpeta restaurada. El flujo `build-artifact` lo ejecuta antes de subir el paquete.

Al cambiar la estable de referencia, comprueba todos los archivos desde su etiqueta. Hasta la versión 1.1.0 son seis y desde la 1.1.1 son nueve. Actualiza `BASE_VERSION` en `scripts/verify_release.py` y `BASE_SHA256` en `scripts/windows-portable.py` con la versión y el SHA-256 verificado del ZIP. Cambia también la URL de `build-artifact.yml`.

Para comprobar la recuperación con archivos firmados de la estable anterior, deja todos sus archivos en una misma carpeta. Desde la candidata, en una terminal compatible con Bash, ejecuta lo siguiente.

```sh
COMETA_BASELINE_DIR="$PWD/previous" COMETA_BASELINE_VERSION=1.2.0 \
  cargo test --locked -p cometa-core --lib -- --ignored --exact update::tests::verify_signed_baseline_and_rehearse_rollback
```

La prueba usa una copia temporal del EXE anterior y rechaza una descarga cortada y una firma ajena. Queda por validar el paquete firmado del borrador según el paso 4. Antes de etiquetar, ejecuta `python3 scripts/verify_release.py --check-tag vX.Y.Z`. Este paso comprueba también la rama, la carpeta y los enlaces de código fuente de la guía de Mac.

## Licencia

Cometa es GPL-3.0-only. Al contribuir aceptas que tu aportación se distribuya bajo esa licencia. Si tu cambio añade código de terceros o una dependencia, indica su licencia y comprueba que es compatible. Las vulnerabilidades se comunican según [SECURITY.md](SECURITY.md), no en un issue público.
