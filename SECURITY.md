# Security policy

[En castellano](#en-castellano)

Cometa accepts software security reports and flight-safety reports through [GitHub private vulnerability reporting](https://github.com/josete734/cometa/security/advisories/new). The latest published version receives fixes.

Use the private form for issues that can cause unexpected aircraft movement, defeat a safety check, leak credentials or install a tampered update. Include the app version (**Ajustes › Sistema › Acerca de**, or **Ajustes › Acerca de** in 0.5.0), what you expected, what happened, and whether you saw it in demo, on a bench or with hardware. Before attaching diagnostics, remove credentials and real flight positions.

The [compatibility guide](docs/COMPATIBILITY.md) describes the scope of hardware checks. Failsafe tests run on a simulated bench and through the read-only USB bench failsafe wizard. From `1.0.0`, the updater strictly verifies an Ed25519 signature (`cometa.exe.sha256.sig`) against the embedded release public key before verifying the executable SHA-256, and MAVLink mission upload is strictly gated to ground/disarmed vehicles.

Since 1.0.4 the Windows updater requires the signed checksum to identify the requested file and version. It replaces only the executable. For new runtime libraries, use Setup or extract the full portable ZIP into a fresh directory. Setup, the portable ZIP and the standalone EXE each have a detached Ed25519 signature over their SHA-256 file. Windows may show an unknown publisher.

The [Apple Silicon download](docs/macos.md) contains a Developer ID signed app notarized by Apple. The ZIP has a SHA-256 file for checking downloads. Keep Gatekeeper enabled. Updates on Mac are manual.

Cometa ([field guide](docs/field-preview.md#review-a-mission-offline)) can save precise GPS positions, photos, video timelines and PDF/GeoJSON reports locally. **F4 → History** lets you disable the mission log. This setting leaves the separate recording, photo and sighting controls unchanged. Downloading a map sends the selected area to IGN or ICGC. Model downloads request pinned files from Hugging Face. Review exports before sharing.

## En castellano

Cometa es una estación de control de dron: lo que falla aquí puede mover una máquina con hélices. Por eso esta política trata por igual las vulnerabilidades clásicas y los **fallos de seguridad de vuelo**.

## Versiones soportadas

| Versión | Soporte |
|---|---|
| [Última versión estable](https://github.com/josete734/cometa/releases/latest) | Sí |
| Versiones anteriores | Actualiza a la última estable |

Solo se corrige la última versión publicada. Las correcciones llegan como una nueva release; no se hacen parches a versiones antiguas.

## Cómo informar de un problema

Usa el **informe privado de vulnerabilidades de GitHub**:

1. Abre el repositorio https://github.com/josete734/cometa.
2. Ve a la pestaña **Security**.
3. Pulsa **Report a vulnerability** y describe el problema.

Sirve igual para un fallo de seguridad de vuelo (ver más abajo). No abras un issue público ni publiques el detalle antes de que haya una corrección: el informe privado existe para eso.

Incluye, si puedes:

- Versión de Cometa en **Ajustes › Sistema › Acerca de**. En la versión 0.5.0 encontrarás **Acerca de** directamente en **Ajustes**.
- Qué esperabas que pasara y qué pasó.
- Pasos para reproducirlo, y si fue con dron real, en banco o con `--demo`.
- El resumen de **F3 → Copiar** y la fase en que falló la conexión. Revisa el mensaje de error antes de enviarlo y conserva los registros completos en privado.

No incluyas contraseñas Wi-Fi, claves de API ni coordenadas de vuelo reales.

## Qué cuenta como fallo de seguridad de vuelo

Es un fallo de seguridad cualquier comportamiento que pueda hacer que **el dron se mueva sin que el operador lo haya querido**, o que **anule una protección**. En concreto:

- Cometa envía sticks, despega o vuelve a casa estando **SEGURO** activo. Cometa siempre arranca en SEGURO y no recuerda el estado entre sesiones; solo `--demo` (sin dron) arranca sin él. La opción `--dry` no tiene efecto.
- Se salta el interbloqueo de neutral (0,25 s con sticks y botones en reposo tras quitar SEGURO o al conectar/cambiar de mando).
- Se despega saltándose la puerta de GPS o el punto de casa sin la confirmación explícita en pantalla. El botón Y del mando no debe despegar sin GPS.
- Falla o se desactiva un failsafe: enlace perdido, batería baja, geocerca o pérdida del mando.
- Una orden (despegar, aterrizar, volver a casa, aterrizar ya) se emite sin acción del operador, o se ejecuta distinta de lo que muestra la pantalla.
- El modo demo, la pestaña ASISTENTE o la detección de VISIÓN llegan a enviar órdenes de vuelo. Por diseño solo informan y nunca tocan el vuelo.
- El actualizador instala algo que no coincide con su SHA-256, o actualiza con el dron conectado o volando.

También son vulnerabilidades las de siempre: ejecución de código, fuga de credenciales (Wi-Fi del dron, claves de API del ASISTENTE), descarga de actualizaciones desde un origen no previsto, o datos personales en registros o diagnósticos.

## Límites conocidos (no son un secreto)

Para que sepas qué está validado y qué no:

- Solo el **DJI Neo** se ha usado con el dron real (enlace, vídeo y telemetría), y aun así los failsafes se han probado en el banco simulado (`cometa --firefight`) y en pruebas de bucle local, no en vuelo libre.
- **ATERRIZAR** y los descensos automáticos por enlace, batería o geocerca se implementan como un descenso sostenido a gas mínimo (ventana de 15 s), no como una orden de aterrizaje del dron. **ATERRIZAR YA** además envía las órdenes FORCE_LANDING y CONFIRM_LANDING, que no se han probado en vuelo. Cometa no garantiza el aterrizaje. Con enlace perdido, el HUD indica que el dron aplicará su propia acción, sin verificar.
- **ELRS/CRSF** se ha probado en banco, sin hélices, el 2026-12-18 (enlace, telemetría y armado); falta validarlo en vuelo, con pérdida de enlace incluida. **Betaflight** ofrece un banco USB de solo lectura, sin pilotaje. **MAVLink** consulta telemetría y transfiere misiones de forma experimental; solo con un perfil DroneBridge o SITL y telemetría de vehículo se puede quitar SEGURO, y los sticks salen tras 0,25 s de neutro. Consulta el [alcance de las pruebas](docs/DRIVERS.md).
- La detección de VISIÓN es experimental y está desactivada por defecto.

Un informe que muestre que algo de esto falla en la práctica es bienvenido. Detalles de cada driver en [docs/DRIVERS.md](docs/DRIVERS.md).

## Qué esperar tras informar

Cometa lo mantiene una sola persona en su tiempo libre, así que no hay plazos de respuesta garantizados. Lo que sí hago:

- Leer cada informe privado y contestar por el mismo hilo de GitHub.
- Tratar primero los fallos de seguridad de vuelo, ya que pueden causar daños físicos.
- Publicar la corrección como nueva release y anotarla en [CHANGELOG.md](CHANGELOG.md). Si procede, se dará crédito a quien informó, salvo que prefiera no aparecer.

Si el problema es grave, la recomendación mientras tanto es no volar con esa función.

## Integridad de las actualizaciones

Cometa puede buscar e instalar actualizaciones desde GitHub (Ajustes › Sistema › Actualizaciones). Esto es lo que hace y lo que no:

- Consulta la última versión estable de `josete734/cometa`. Exige una etiqueta `vX.Y.Z`, un enlace HTTPS único por archivo en esa etiqueta y una versión posterior para instalar.
- Verifica la firma Ed25519 de `cometa.exe.sha256` con la clave integrada antes de descargar el ejecutable. Desde la 1.0.4 también comprueba que la firma cubre el nombre y la versión solicitados. El SHA-256 del ejecutable debe coincidir. Solo se instala en Windows.
- El actualizador sustituye únicamente el ejecutable y rechaza los antiguos paquetes de bibliotecas por separado. Para cambiar las DLL, extrae el ZIP completo en una carpeta nueva.
- La app desactiva ACTUALIZAR y REINICIAR AHORA mientras el dron está enlazado o en vuelo.

### Límites de la verificación

- Windows puede mostrar un aviso de SmartScreen porque el ejecutable carece de firma Authenticode.
- En Windows, el instalador, el ZIP portátil y el EXE independiente incluyen cada uno una suma SHA-256 y una firma Ed25519 de esa suma. Comparar solo el hash detecta una descarga dañada. Para verificar también la procedencia hace falta comprobar la firma con una clave pública de confianza.
- En [Mac con Apple Silicon](docs/macos.md#instalación-en-mac), la app del ZIP oficial está firmada con Developer ID y notarizada por Apple. El ZIP dispone de una suma SHA-256 para comprobar la descarga. Mantén Gatekeeper activado. La actualización es manual.
- La comprobación al arrancar envía tu IP a GitHub. Se puede desactivar con el interruptor "Buscar al arrancar".

Para verificar a mano un `cometa.exe` descargado, compara su SHA-256 con el contenido de `cometa.exe.sha256` de la misma release, por ejemplo con `Get-FileHash .\cometa.exe -Algorithm SHA256` en PowerShell. Si no coincide, no lo ejecutes e infórmame.

## Datos y claves

- En Cometa ([guía de campo](docs/field-preview.md#misiones-y-mapas-sin-conexión)), los informes PDF, el GeoJSON, los avistamientos y las pistas JSONL pueden contener posiciones GPS precisas, imágenes y horas. Revisa los archivos antes de compartirlos. Puedes desactivar el registro local de misiones en **F4 → Historial**. La grabación de vídeo, las fotos y los avistamientos tienen controles independientes.
- Al descargar mapas se envía al IGN o al ICGC el área elegida. La tienda obtiene los modelos desde Hugging Face al pulsar **Descargar**. La verificación, las pruebas con fotos y la inferencia son locales.
- Las carpetas de configuración elegidas mediante `COMETA_HOME` quedan aisladas de la importación automática de credenciales Wi-Fi antiguas.
- La pestaña ASISTENTE no envía nada fuera del equipo si no hay proveedor o si usas Ollama en local (si apuntas Ollama a otra máquina, los datos salen igual). Con cualquier otro proveedor envía a un tercero telemetría (con la posición redondeada a unos 100 m), las primeras 40 líneas del último informe de vuelo tal cual y los últimos avistamientos (posición redondeada). Está sin configurar por defecto.
- Desde la versión 1.0.3, Cometa usa DPAPI del usuario de Windows para la clave del asistente, las credenciales Wi-Fi y la identidad Bluetooth. Convierte los archivos anteriores al leerlos. Las copias antiguas y las copias de seguridad pueden seguir en texto plano.
- En macOS estos archivos permanecen sin cifrar con permisos 0600. Protege tu cuenta y no compartas la carpeta de configuración.

Más información en [README.md](README.md) y [docs/uso.md](docs/uso.md).
