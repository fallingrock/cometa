# Cometa on Mac · Apple Silicon

[Español](#instalación-en-mac) · [Windows](en/install.md) · [Release notes](../CHANGELOG.md)

## Install from source

This is a local build for Apple Silicon. You need a native arm64 Terminal, Xcode Command Line Tools, [Homebrew](https://brew.sh/), stable Rust, Python 3.9 or later and FFmpeg 9.1. The installer requires internet access. It produces an app for this Mac with a local signature. There is no notarized Mac download. Intel Macs have not been tested.

1. If needed, run `xcode-select --install` and finish the Apple installer first.
2. Install any missing tools. If Rust is already managed with rustup, skip `rust` in the Homebrew command.

   ```sh
   brew install rust ffmpeg pkg-config python
   ```

3. Open Terminal in a folder where you can create a new checkout. Run these commands.

   ```sh
   git clone --depth 1 --branch v1.0.3 https://github.com/josete734/cometa.git cometa-1.0.3
   cd cometa-1.0.3
   bash scripts/install-macos.sh
   open "$HOME/Applications/Cometa.app"
   ```

   If you downloaded the [source ZIP](https://github.com/josete734/cometa/archive/refs/tags/v1.0.3.zip), extract it, open Terminal in the extracted folder and run only the last two commands.

The installer builds from the locked dependencies, bundles your FFmpeg libraries and checks the SHA-256 of ONNX Runtime for CPU. It verifies the local signature, video conversion, local UDP and runtime loading before replacing an earlier Cometa installation. The previous app goes into a separate backup folder in `~/Applications`. Your settings and downloaded models live outside the app in `~/.cometa-rs`. Select **F2 → Model store** to download weights.

Choose **Fly in simulator** for an offline session. **F9** exits the demo. **F6 → System → Language** follows the system by default. You may need to hold Fn to use the function keys.

## Check the connection on the ground

- Quit demo mode before connecting. Allow Bluetooth, local network or camera access when macOS asks for a feature you selected.
- If Cometa requests confirmation on the Neo, follow the prompt once. Wait for the app to confirm or report a timeout. Press **Cancel** to end a pending attempt. Bluetooth discovery, button confirmation, Wi-Fi association, telemetry and live video are separate steps.
- An **OK LOCAL** self-test cannot confirm the radio or camera. A physical Neo retest on macOS is pending. To report a problem, include the last stage and the exact message after removing personal information. Use **F3 → Copy** for a filtered summary. Keep raw logs private.
- To update, quit Cometa and run the installer from a fresh checkout of the desired tag. If installation fails, keep the previous app and report the failed step. Do not disable macOS security controls.

## Instalación en Mac

En un Mac con Apple Silicon, instala las herramientas de Xcode y Homebrew, y sigue los comandos anteriores. Si ya tienes Rust con rustup, omite `rust` en la orden de Homebrew. También puedes descomprimir el [código fuente](https://github.com/josete734/cometa/archive/refs/tags/v1.0.3.zip), abrir Terminal en esa carpeta y ejecutar las dos últimas órdenes. Esta versión se compila y se firma localmente. Falta la notarización para distribuir un binario de Mac. No se ha probado en Intel.

La app queda en `~/Applications/Cometa.app`. Al actualizar, el instalador guarda la versión anterior en una carpeta de respaldo y conserva la configuración y los modelos en `~/.cometa-rs`. Los pesos se descargan desde **F2 → Tienda de modelos**. Pulsa **F9** para salir de la demo y **F6 → Sistema → Idioma** para cambiar el idioma.

Para comprobar el enlace en tierra, sal de la demo y concede los permisos que solicite macOS para la función elegida. Si aparece el aviso de confirmación, sigue la indicación de Cometa y espera el resultado. **Cancelar** interrumpe el intento en curso. El autodiagnóstico local no prueba el enlace real ni la capturadora. Queda pendiente repetir el emparejamiento con un Neo físico en Mac. Si falla, indica la fase y el mensaje de error sin datos privados. **F3 → Copiar** genera un resumen filtrado.
