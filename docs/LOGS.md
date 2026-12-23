# Registro y diagnóstico

**Ajustes › Registro** (**F3**) enseña lo que hace Cometa y prepara el diagnóstico para pedir ayuda. Las líneas técnicas están en inglés. [English](#english).

## Qué hay

- **Registro**: las líneas, de la más antigua a la más nueva. En **Qué se ve** eliges **Todo**, **Avisos** o **Errores**. Puedes usar **Buscar en el registro**, **Pausar** para leer con calma y tocar una línea para verla entera.
- **Control y avisos**: cuándo ha cambiado quién manda y qué avisos han sonado. Que una orden saliera de tu equipo no confirma que el dron la recibiera.
- **Vaciar el registro** (la papelera) borra lo que ves y ese historial. El archivo del disco se conserva.

## Copiar, guardar o enviar

Los tres botones usan el mismo paquete: un resumen de la sesión (versión, sistema, estado del enlace y contadores) y las líneas recientes del registro.

| Botón | Qué hace |
|---|---|
| **Copiar** | Lo pone en el portapapeles |
| **Guardar** | Crea `cometa-diagnostic-<fecha>-<hora>.txt` en la carpeta de vuelos |
| **Enviar diagnóstico** | Te lo enseña primero. Al pulsar **Abrir la incidencia** se abre el formulario de GitHub y **lo envías tú** |

Lee la vista previa antes de abrir la incidencia: **la incidencia es pública**. Cometa no tiene servidor para esto ni lleva ninguna clave de GitHub. Si el texto no cabe en el enlace, se guarda como archivo para que lo adjuntes.

## Qué se tacha

El texto se tacha antes de enseñarlo, guardarlo o enviarlo:

- contraseñas, claves, tokens, PSK y cabeceras de autorización;
- SSID, BSSID y direcciones MAC (en Wi-Fi, el nombre del dron es su SSID);
- números de serie;
- tu carpeta de usuario (queda `~` o `%USERPROFILE%`);
- usuario y contraseña dentro de una URL;
- coordenadas, que quedan con dos decimales;
- texto leído por OCR y matrículas.

El tráfico ADS-B, las zonas de ENAIRE y el texto de OCR no se copian al diagnóstico. Aun así, el contexto puede identificar un sitio o una sesión. No pegues en público el archivo en bruto.

## El archivo en disco

`cometa.log` está en la carpeta de datos de Cometa ([dónde está](uso.md)). Al pasar de 5 MB se renombra a `cometa.log.1`. Si Cometa se cierra por un fallo, deja `crash.log` al lado. Cada línea tiene esta forma:

```
AAAA-MM-DD HH:MM:SS.mmm LEVEL [target] event key=value
```

`LEVEL` es `DEBUG`, `INFO`, `WARN`, `ERROR` o `CRIT`. En pantalla se ven como **Detalle**, **Nota**, **Aviso** y **Error**.

## English

**Settings › Log** (**F3**) shows what Cometa is doing and builds the diagnostic for a bug report. Technical lines are in English.

**Log** lists the lines: filter with **What to show** (**All**, **Warnings**, **Errors**), search, pause, or tap a line to read it whole. **Controls and alerts** shows who was in control and which alerts sounded; a command leaving your computer does not confirm the drone received it. **Clear the log** empties the screen and that history; the file is kept.

**Copy**, **Save** and **Send diagnostics** use the same package: a session summary and the recent lines. **Save** writes `cometa-diagnostic-<date>-<time>.txt` in the flights folder. **Send diagnostics** shows the text first; **Open the issue** opens a GitHub form that you submit yourself. **Read the preview before that: the issue is public.** There is no Cometa server and no GitHub token. If the text does not fit in the link, it is saved as a file to attach.

Redacted before you see it: passwords, keys, tokens, PSKs, authorization headers, SSIDs, BSSIDs, MAC addresses, serial numbers, your home folder, user and password in URLs, coordinates beyond two decimals, OCR text and number plates. ADS-B tracks, ENAIRE zones and OCR text are not copied. Context can still identify a place or a session.

`cometa.log` lives in Cometa's data folder and rotates to `cometa.log.1` past 5 MB; a crash leaves `crash.log` beside it. Line format: `YYYY-MM-DD HH:MM:SS.mmm LEVEL [target] event key=value`, with `DEBUG`, `INFO`, `WARN`, `ERROR` or `CRIT`.
