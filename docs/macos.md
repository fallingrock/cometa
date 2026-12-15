# Cometa on Mac · Apple Silicon

[Español](#instalación-en-mac) · [Windows](en/install.md) · [Release notes](../CHANGELOG.md)

## Install from source

**Finder shortcut** · After steps 1 and 2, extract the 1.1.1 source ZIP linked below and open **Install Cometa.command**. It checks the prerequisites, runs the same local build as Terminal and reveals the app in Finder. If macOS blocks a downloaded script, use the Git checkout in step 3. Keep Gatekeeper enabled.

This is a local build for Apple Silicon. You need a native arm64 Terminal, Xcode Command Line Tools, [Homebrew](https://brew.sh/), stable Rust, Python 3.9 or later and FFmpeg 9.1. The installer requires internet access. It produces an app for this Mac with a local signature. There is no notarized Mac download. Intel Macs have not been tested.

1. If needed, run `xcode-select --install` and finish the Apple installer first.
2. Install any missing tools. If Rust is already managed with rustup, skip `rust` in the Homebrew command.

   ```sh
   brew install rust ffmpeg pkg-config python
   ```

3. Open Terminal in a folder where you can create a new checkout. Paste the commands together. If a step fails, the remaining commands will stop.

   ```sh
   git clone --depth 1 --branch v1.1.1 https://github.com/josete734/cometa.git cometa-1.1.1 &&
   cd cometa-1.1.1 &&
   bash scripts/install-macos.sh &&
   open "$HOME/Applications/Cometa.app"
   ```

   If you downloaded the [source ZIP](https://github.com/josete734/cometa/archive/refs/tags/v1.1.1.zip), extract it, open Terminal in the extracted folder and run only the last two commands.

The installer builds from the locked dependencies, bundles your FFmpeg libraries and checks the SHA-256 of ONNX Runtime for CPU. It verifies the local signature, video conversion, local UDP and runtime loading before replacing an earlier Cometa installation. The previous app goes into a separate backup folder in `~/Applications`. Your settings and downloaded models live outside the app in `~/.cometa-rs`. Select **F2 → Model store** to download weights.

Choose **Fly in simulator** for an offline session. **F9** exits the demo. **F7 → System → Language** follows the system by default. You may need to hold Fn to use the function keys.

## Update or roll back

Check the installed version in **F7 → System → About**, quit Cometa and use a fresh checkout of the version you want. Each tag contains its own script. The installer in v1.0.4 predates the downgrade check and ignores arguments, including `--help`. To check for protection without running an installer, use `grep -F -- --allow-downgrade scripts/install-macos.sh`.

Installers with this option read the existing app’s `Info.plist` before building and again before replacement. They allow reinstalls and upgrades. For the same base version, the order is alpha → beta → rc → stable. To intentionally install an earlier version with a compatible script, run `bash scripts/install-macos.sh --allow-downgrade` from that checkout.

The override still rejects unknown or inconsistent versions, other apps and linked bundles. To keep the current app in place, install separately with `COMETA_INSTALL_DIR="$HOME/Applications/Cometa-test" bash scripts/install-macos.sh`. Both copies use the same user data by default. Restoring a previous app from its `Cometa-backup.*` folder restores only the app. Keep a separate backup of your data.

## Check the connection on the ground

- Quit demo mode before connecting. Allow Bluetooth, local network or camera access when macOS asks for a feature you selected.
- If Cometa requests confirmation on the Neo, follow the prompt once. Wait for the app to confirm or report a timeout. Press **Cancel** to end a pending attempt. Bluetooth discovery, button confirmation, Wi-Fi association, telemetry and live video are separate steps.
- An **OK LOCAL** self-test cannot confirm the radio or camera. A physical Neo retest on macOS is pending. To report a problem, include the last stage and the exact message after removing personal information. Use **F3 → Copy** for a filtered summary. Keep raw logs private.
- If installation fails, keep the previous app and report the failed step. Do not disable macOS security controls.

## Instalación en Mac

**Desde Finder** · Una vez instalados los requisitos, extrae el ZIP del código fuente y abre **Install Cometa.command**. Comprueba las herramientas, compila la aplicación y la muestra en Finder. Si macOS bloquea el archivo descargado, utiliza los comandos de Git del paso 3. Mantén activas las protecciones del sistema.

En un Mac con Apple Silicon, instala las herramientas de Xcode y Homebrew. Pega el bloque de instalación completo en Terminal. Si falla un paso, los siguientes se detendrán. Si ya tienes Rust con rustup, omite `rust` en la orden de Homebrew. También puedes descomprimir el [código fuente](https://github.com/josete734/cometa/archive/refs/tags/v1.1.1.zip), abrir Terminal en esa carpeta y ejecutar las dos últimas órdenes. Esta versión se compila y se firma localmente. Falta la notarización para distribuir un binario de Mac. No se ha probado en Intel.

La app queda en `~/Applications/Cometa.app`. Al actualizar, el instalador guarda la versión anterior en una carpeta de respaldo y conserva la configuración y los modelos en `~/.cometa-rs`. Los pesos se descargan desde **F2 → Tienda de modelos**. Pulsa **F9** para salir de la demo y **F7 → Sistema → Idioma** para cambiar el idioma.

### Actualizar o volver a una versión anterior

Comprueba la versión instalada en **F7 → Sistema → Acerca de**, cierra Cometa y usa una copia nueva del código de la versión elegida. Cada etiqueta incluye su propio instalador. El de v1.0.4 carece de esta protección e ignora los argumentos, incluso `--help`. Puedes comprobar si el instalador ofrece la protección sin ejecutarlo con `grep -F -- --allow-downgrade scripts/install-macos.sh`.

Los instaladores que admiten `--allow-downgrade` consultan el archivo `Info.plist` antes de compilar y justo antes de sustituir la app. Permiten reinstalar la misma versión o avanzar a otra posterior. Para una misma versión base, el orden es alpha → beta → rc → estable. Si quieres volver atrás con un instalador compatible, ejecuta `bash scripts/install-macos.sh --allow-downgrade` desde esa versión del código.

La opción sigue rechazando versiones desconocidas o contradictorias, otras aplicaciones y paquetes enlazados. Para conservar la app actual, instala otra copia con `COMETA_INSTALL_DIR="$HOME/Applications/Cometa-test" bash scripts/install-macos.sh`. Ambas usan los mismos datos de usuario por defecto. Recuperar la app desde la carpeta `Cometa-backup.*` solo restaura la aplicación. Guarda los datos por separado.

### Comprobar la conexión en tierra

Para comprobar el enlace en tierra, sal de la demo y concede los permisos que solicite macOS para la función elegida. Si aparece el aviso de confirmación, sigue la indicación de Cometa y espera el resultado. **Cancelar** interrumpe el intento en curso. El autodiagnóstico local no prueba el enlace real ni la capturadora. Queda pendiente repetir el emparejamiento con un Neo físico en Mac. Si falla, indica la fase y el mensaje de error sin datos privados. **F3 → Copiar** genera un resumen filtrado.
