# Instalar y actualizar Cometa

Elige la descarga para Mac o Windows. Los modelos se descargan a petición desde la app.

Estas descargas corresponden a **Cometa 1.13.4**. Consulta las [novedades de cada versión](../CHANGELOG.md).

## Mac con Apple Silicon

Con **macOS 14 o posterior**, descarga [Cometa-macOS-arm64.zip](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-macOS-arm64.zip). Descomprime el ZIP, arrastra `Cometa.app` a **Aplicaciones** o a `~/Applications` y ábrela desde allí. La app está firmada con Developer ID y Apple la ha notarizado. No necesitas Rust ni Homebrew. Consulta la [guía de Mac](macos.md#instalación-en-mac) o el [manual](https://josete734.github.io/cometa/es/manual/#install).

## Windows (Legion Go o PC)

**Recomendado** · Descarga [Cometa-Setup-x64.exe](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Setup-x64.exe), cierra Cometa si está abierto y ejecuta el instalador. Incluye FFmpeg y ONNX Runtime. Se instala para tu usuario y crea un acceso en Inicio. Para reparar archivos que falten, vuelve a ejecutar el instalador. Puedes desinstalarlo desde las aplicaciones instaladas de Windows.

**Si Windows 11 indica que falta una DLL** · El archivo `cometa.exe` suelto sirve para actualizar una copia existente. Utiliza el instalador de arriba o extrae todo el ZIP a una carpeta nueva. Si el error persiste, apunta el nombre exacto de la biblioteca y la versión de Windows. Evita las descargas de DLL sueltas.

**Microsoft Visual C++ x64** · El instalador comprueba el entorno de ejecución. Si falta o está desactualizado, te pide permiso para descargarlo de Microsoft. Este paso requiere conexión y puede solicitar autorización de administrador. Para preparar un equipo que usará el ZIP sin conexión, instala antes [Visual C++ x64 de Microsoft](https://aka.ms/vc14/vc_redist.x64.exe).

## Opción portátil

Descarga [Cometa-Windows-x64.zip](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Windows-x64.zip) y su [archivo de comprobación SHA-256](https://github.com/josete734/cometa/releases/download/v1.13.4/Cometa-Windows-x64.zip.sha256). Conserva sus nombres originales. Abre PowerShell en la carpeta que contiene ambos archivos y pega el bloque completo de una vez.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $folder = '.\Cometa'
    $zip = '.\Cometa-Windows-x64.zip'
    $expected = (Get-Content -LiteralPath "$zip.sha256" -TotalCount 1).Split(' ')[0]
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) { throw 'El SHA-256 no coincide' }
    $dest = New-Item -ItemType Directory -Path $folder -ErrorAction Stop
    Expand-Archive -LiteralPath $zip -DestinationPath $dest.FullName -ErrorAction Stop
    Start-Process -FilePath (Join-Path $dest.FullName 'cometa.exe') -WorkingDirectory $dest.FullName
}
```

El bloque crea una carpeta nueva llamada `Cometa`. Si ya existe o falla la extracción, el bloque se detiene antes de abrir la aplicación. Para crear otra copia o repetir el intento, cambia `$folder` por un nombre libre como `'.\Cometa-2'` y vuelve a ejecutar el bloque completo. Conserva intacta la instalación anterior.

El ZIP incluye FFmpeg y ONNX Runtime para CPU. Conserva los archivos juntos en una carpeta con permiso de escritura. Puedes pasar directamente al primer arranque.

## Instalación manual con el ejecutable suelto

### 1. Descargar

En la [versión 1.13.4](https://github.com/josete734/cometa/releases/tag/v1.13.4) están disponibles estos archivos.

- `cometa.exe`
- `cometa.exe.sha256`
- `cometa.exe.sha256.sig` (firma Ed25519 del archivo de sumas)

### 2. Verificar el SHA-256

La primera línea de `.sha256` contiene `<hash>  cometa.exe`. Desde la versión 1.0.4, la segunda identifica la versión y también forma parte de la firma. Puedes comparar el hash en PowerShell desde la carpeta de la descarga.

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $expected = (Get-Content -LiteralPath .\cometa.exe.sha256 -TotalCount 1).Split(' ')[0]
    $actual = (Get-FileHash -LiteralPath .\cometa.exe -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw 'El SHA-256 no coincide' }
    'SHA-256 OK'
}
```

La comparación manual detecta una descarga dañada. Desde la versión 1.0.0, el actualizador también comprueba la firma Ed25519 del archivo de sumas con la clave pública integrada en Cometa. Esta firma es independiente de Authenticode de Windows.

### 3. Dejar las librerías junto al exe

Para la instalación manual, coloca el ejecutable y estas bibliotecas en una carpeta nueva.

| Qué | Para qué | Obligatorio |
| --- | --- | --- |
| DLL de FFmpeg 9.1 (`avcodec-*.dll`, `avformat-*.dll`, `avutil-*.dll`, `swscale-*.dll` y el resto de la carpeta `bin` de la build) | Decodificar el vídeo HEVC y remuxar las grabaciones a MP4 | Sí: el exe está enlazado dinámicamente con FFmpeg |
| `onnxruntime.dll` | Detección de VISIÓN | No |
| `DirectML.dll` | Aceleración por GPU de la detección. En Windows Cometa intenta DirectML y, si la sesión no se crea, usa CPU | No |
| `models\` | Modelos de detección. No se copian a mano: Cometa crea la carpeta junto al exe al descargarlos desde **F2 › Tienda de modelos** | No |

Notas:

- Descarga [FFmpeg 9.1 para Windows x64 de BtbN](https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-gpl-shared-9.1.zip) y copia todas las DLL de la carpeta `bin`. Su SHA-256 figura en el [proceso de compilación](https://github.com/josete734/cometa/blob/main/.github/workflows/build-artifact.yml). Si actualizas desde Cometa 0.5.0, conserva tus DLL de FFmpeg 9.1. El panel Acerca de solo muestra si hay algún `avcodec-*.dll`.
- Sin `onnxruntime.dll` o sin modelos, Cometa arranca igual y la detección figura como no disponible con el motivo en pantalla. Alternativa a la DLL junto al exe: la variable `ORT_DYLIB_PATH`.
- Cometa se instala sin pesos. En **F2 → Tienda de modelos** puedes [descargar 21 pesos de 11 modelos](uso.md#visión-f2) o importar el modelo térmico BAMBI desde un archivo ONNX local. La descarga comienza al pulsar **Descargar**.
- Para comprobar qué ha encontrado Cometa: Ajustes › Sistema › Acerca de indica si hay `onnxruntime.dll`, `DirectML.dll` y un `avcodec-*.dll` junto al exe (no mira `ORT_DYLIB_PATH` ni comprueba que carguen) y lista los modelos detectados.

### 4. SmartScreen

El exe no está firmado, así que Windows SmartScreen puede mostrar «Windows protegió su PC». Tras verificar el SHA-256, pulsa «Más información» y «Ejecutar de todas formas».

### 5. Primer arranque

1. Ejecuta `cometa.exe`. En Windows abre a pantalla completa; F11 alterna.
2. Cometa arranca en SEGURO (los sticks no llegan al dron) hasta que lo quitas a mano en esa sesión. Es el estado esperado; la única excepción es `--demo`, que no tiene dron.
3. Si es la primera vez, sigue con [primer-vuelo.md](primer-vuelo.md) para conectar el dron.
4. Para probar la interfaz sin dron, ejecuta `.\cometa.exe --demo` en PowerShell desde la carpeta nueva.

Cometa solo admite una instancia de la interfaz, también en `--demo` porque F9 permite volver a inicio. Una segunda copia sale con un aviso (código 3). Los modos de diagnóstico siguen disponibles.

### 6. Comprobar la instalación con `--selftest`

El ejecutable de Windows usa una interfaz gráfica. Abre PowerShell en la nueva carpeta que contiene `cometa.exe` y ejecuta este bloque para esperar a que termine el autodiagnóstico y leer su salida.

```powershell
Start-Process .\cometa.exe -ArgumentList '--selftest' -Wait -NoNewWindow `
  -RedirectStandardOutput selftest.txt
Get-Content .\selftest.txt
```

El resultado **OK LOCAL** verifica UDP local y conversión de vídeo. Revisa por separado el estado de la Wi-Fi, los modelos y ONNX Runtime. El enlace real, la telemetría y la cámara siguen sin probar.

`cometa.exe --version` (misma técnica de redirección) imprime la versión.

## Actualizar desde la app

Abre **Ajustes (F7) › Sistema › Actualizaciones**.

**Mac** · Para actualizar a mano, desconecta el equipo y cierra Cometa. Descomprime el ZIP para Mac de la nueva versión y sustituye `Cometa.app` en la misma carpeta. Consulta la [guía de Mac](macos.md#instalación-en-mac).

**Windows** · Si actualizas desde la 0.5.0, **Actualizaciones** y **Acerca de** aparecen directamente en **Ajustes**.

1. **BUSCAR** consulta la última release en GitHub. Con el interruptor «Buscar al arrancar» (activo por defecto) lo hace al abrir; GitHub ve tu IP. Puedes desactivarlo. En demo no consulta.
2. Si hay una versión nueva, pulsa **Novedad** en la barra superior para ver sus notas en **Ajustes › Sistema**.
3. **ACTUALIZAR A X.Y.Z** (solo en Windows) comprueba primero la firma de `cometa.exe.sha256` y después el SHA-256 de `cometa.exe`. Si falla alguna comprobación, se cancela la instalación.
4. Al terminar aparece **REINICIAR AHORA**: Cometa se relanza con los mismos argumentos.

Qué sustituye: solo `cometa.exe`. El exe anterior queda como `cometa.exe.old` (se borra en el siguiente arranque; si Windows lo tiene bloqueado, usa `.old1`…`.old9`). El cambio se hace con una operación de Windows que sustituye el archivo de una vez; si falla a medias, Cometa devuelve el exe anterior a su sitio antes de reintentar. Las DLL de FFmpeg, ONNX Runtime, DirectML y los modelos no se actualizan: si una versión nueva exigiera otras DLL, hay que reponerlas a mano.

Si **ACTUALIZAR** o **REINICIAR** aparecen desactivados, revisa el aviso bajo el botón. Detén la grabación, cierra el vídeo externo o el banco USB, sal de la demo y termina cualquier conexión activa o pendiente. Una conexión fallida que ya terminó no impide actualizar.

Errores habituales: «GitHub limita las consultas» (espera un rato), «sin conexión con GitHub», o el hash no coincide (no se instala nada).

Si falla la actualización, sigue las instrucciones del ZIP con un nombre de carpeta nuevo. Conserva la carpeta anterior hasta comprobar que la nueva copia funciona.

## Compilar en macOS y Linux

Para compilar `Cometa.app` en un Mac con Apple Silicon, sigue la [guía de compilación](macos.md#compilar-desde-el-código-fuente). Las instrucciones siguientes solo generan el ejecutable de terminal.

Para compilar necesitas Rust estable, las librerías de desarrollo de FFmpeg y libclang (la CI de Windows lo fija con `LIBCLANG_PATH`). En Linux no hay receta probada: probablemente también hagan falta las librerías de desarrollo de D-Bus y udev.

```sh
# solo macOS, sin verificar en campo
brew install ffmpeg pkg-config
git clone --branch v1.13.4 --depth 1 https://github.com/josete734/cometa.git && cd cometa
cargo build --release
./target/release/cometa --demo
```

La compilación del ejecutable necesita FFmpeg: compilar sin él no está soportado.

Limitaciones fuera de Windows:

- Se decodifica por software (D3D11VA es solo Windows) y la ventana no arranca a pantalla completa.
- La Wi-Fi automática del dron solo existe en macOS (`networksetup`); en Linux hay que gestionarla a mano y usar `--no-wifi`.
- `--usb`, el HID de la Legion y el BLE por WinRT son solo Windows. macOS y Linux usan `btleplug`.
- ONNX Runtime se busca como `libonnxruntime.dylib` (también en Linux) o en `ORT_DYLIB_PATH`.
- Estos sistemas no se han verificado en campo con el dron; el uso probado es Windows.

## Dónde guarda los datos

En Windows hay dos carpetas distintas. En macOS y Linux, sin otra unidad ni ruta personalizada, ambas son `~/.cometa-rs`. `COMETA_HOME` cambia la carpeta de configuración y la ruta de respaldo de los vuelos. `COMETA_FLIGHTS` permite elegir otra carpeta para los vuelos.

| Carpeta | Windows | macOS / Linux | Contenido |
| --- | --- | --- | --- |
| Configuración | `%LOCALAPPDATA%\cometa-rs` | `~/.cometa-rs` | `settings.json`, `perfiles.json`, `wifi_creds.json`, `ble_identity.json`, `cometa.log`, `crash.log`, `paused_profiles.json` (solo mientras hay perfiles Wi-Fi pausados), `keys\` del asistente, `maps\` (mapas sin conexión); en macOS/Linux también el bloqueo de instancia única (`cometa-rs.lock`) |
| Datos de vuelo | `Documentos\cometa-rs`, o `<unidad>\cometa` en la primera unidad extraíble | `~/.cometa-rs`, o `/Volumes/<u>/cometa` / `/media/...` | Grabaciones `.hevc`/`.mp4`, fotos `foto-*.png`, `telemetria-*.csv`, `captura-*.pcap`, `cometa-diagnostic-*.txt`, `informe-*.md`, `avistamientos\`, carpetas `video-*\` (grabación doble), `missions\` y `reports\`, `ultima-posicion.json` y `posiciones-AAAA-MM-DD.csv` (posición del dron, del piloto y del despegue, cada segundo mientras se conoce la del dron) |

La carpeta de vuelo se elige una vez por arranque, por este orden: carpeta fijada en los ajustes, variable `COMETA_FLIGHTS`, unidad extraíble, carpeta de usuario. En Windows solo cuentan las unidades marcadas como extraíbles; un disco USB que Windows declara fijo no se detecta. El registro de arranque indica cuál se usó. Detalle de los ficheros: [uso.md](uso.md).

**Mac con volúmenes compartidos.** La selección automática de la 1.13.4 puede elegir un volumen de red montado en `/Volumes`. Antes de registrar ubicaciones o grabar vídeo, comprueba el destino en **F7 → Sistema → Acerca de**. Para guardar los vuelos en el Mac, fija `flights_dir_override` en `settings.json` a una ruta local absoluta con la app cerrada. Esa elección tiene prioridad sobre `COMETA_FLIGHTS`.

- Windows protege las credenciales de Wi-Fi, la identidad Bluetooth y las claves del asistente mediante DPAPI. En macOS estos archivos tienen permisos privados de usuario y se almacenan sin cifrado. No compartas la carpeta.
- En **F3**, Copiar, Guardar y Enviar usan el mismo paquete redactado: resumen de fases y contadores más el registro técnico en inglés. La redacción elimina claves, redes, seriales, rutas del usuario y coordenadas exactas antes de guardar. **Enviar** abre GitHub con una vista previa previa y el formulario lo envías tú; si el paquete es largo se guarda el `.txt` para adjuntarlo.

## Desinstalar

Cometa no instala servicios, entradas de registro ni accesos propios. Excepción: Windows conserva el perfil Wi-Fi del dron (DJI-NEO-…) que Cometa añadió al conectar; bórralo con `netsh wlan delete profile name="<SSID>"` o desde Ajustes de Windows.

1. Cierra Cometa.
2. Borra la carpeta donde dejaste `cometa.exe` y las DLL.
3. Opcional: borra la carpeta de configuración (pierdes ajustes, perfiles y credenciales Wi-Fi guardadas) y la de datos de vuelo (pierdes grabaciones e informes).

Si Cometa pausó perfiles Wi-Fi de Windows durante una conexión y se cerró de golpe, los restaura en el siguiente arranque.

## Ver también

[README.md](../README.md) · [primer-vuelo.md](primer-vuelo.md) · [FAQ.md](FAQ.md) · [THIRD-PARTY.md](../THIRD-PARTY.md) (licencias de FFmpeg, ONNX Runtime y DirectML)
