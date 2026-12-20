# Registro, diagnóstico y envío

**Cometa 1.13.0.** El registro técnico va en inglés. La interfaz sigue en los siete idiomas. [English](#english).

## Qué se escribe

Cada línea tiene la forma `ts LEVEL [target] event key=value`. Los niveles son `DEBUG`, `INFO`, `WARN`, `ERROR` y `CRIT`. INFO es lo que ves por defecto. DEBUG cabe en el fichero rotativo y se puede filtrar en **F3**.

El anillo en memoria y `cometa.log` comparten el mismo texto. El fichero rota a `cometa.log.1` al pasar de 5 MB (dos ficheros). `crash.log` está en inglés. Un hilo aparte escribe en disco: el registro no espera al mando.

## Qué se redacta

La redacción ocurre al ingerir la línea. El anillo, el fichero y el paquete que copias, guardas o envías salen ya redactados. Se tapan, entre otras cosas:

- claves, tokens, PSK y cabeceras de autorización;
- SSID, BSSID y el nombre del dron en los registros de Wi-Fi;
- números de serie;
- rutas de inicio (`~` o `%USERPROFILE%`);
- usuario y contraseña dentro de una URL;
- coordenadas con más de dos decimales;
- texto OCR y matrículas.

Revisa igualmente la vista previa: un resumen puede seguir siendo identificable por el contexto.

## F3 · Copiar, Guardar y Enviar

**Copiar**, **Guardar** y **Enviar** usan el mismo paquete: el resumen de la sesión y el registro técnico en inglés.

**Enviar** muestra primero esa vista previa y avisa de que la incidencia será pública. Abre un formulario de GitHub (`fallo.yml`) para que lo envíes tú. No hay servidor de Cometa ni un token dentro del programa. Si el texto no cabe en la URL, Cometa guarda `cometa-diagnostic-*.txt` para que lo adjuntes. La plantilla admite `.txt` y `.log`.

No pegues el registro en bruto de una versión anterior si todavía puede contener una clave.

## Privacidad que no entra en F3

El tráfico ADS-B, los polígonos de ENAIRE y el texto reconocido por OCR no se copian al diagnóstico. La meteorología, si está activa, resume viento y racha sin coordenadas finas.

## English

Technical lines are always English: `ts LEVEL [target] event key=value`. The interface stays in the seven languages. The in-memory ring and `cometa.log` share redacted text. The file rotates at 5 MB into `cometa.log.1`. A background writer keeps logging off the control path.

Redaction runs as the line is stored. It covers keys, tokens, PSKs, authorization headers, SSIDs, BSSIDs, the aircraft name in Wi-Fi logs, serials, home paths, URL userinfo, coordinates with more than two decimals, and OCR or plate text.

In **F3**, **Copy**, **Save** and **Send** export that same package. **Send** shows a preview, then opens a GitHub issue you submit yourself. There is no Cometa backend and no token in the binary. If the text does not fit in the URL, Cometa saves `cometa-diagnostic-*.txt` for you to attach. The issue form accepts `.txt` and `.log`.

ADS-B tracks, ENAIRE polygons and recognized text are not copied into the diagnostic. Read the preview before publishing: context can still identify a place or a session.
