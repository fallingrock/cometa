# Panel web local

Cometa 1.7.0 incluye un panel web **local y de solo lectura** para consultar vuelos, rutas, gráficas y vídeos desde el navegador del propio equipo o de un móvil, tableta u ordenador de la red. No hay cuentas, nube ni servicio externo: el panel solo lee la carpeta de vuelos configurada en Cometa.

## Activación

En **Ajustes → Sistema → Panel web local**:

1. Activa **Panel web local**. Arranca apagado por defecto.
2. Elige el puerto (por defecto **8090**, rango 1024–65535).
3. Elige el alcance:
   - **Solo este equipo**: escucha únicamente en `127.0.0.1`. No pide código ni emparejamiento. Es el valor inicial.
   - **Red local**: escucha en la interfaz de la red local. Cualquier dispositivo de la red necesita el código de 6 dígitos. Windows pedirá permitir la conexión la primera vez. El router no abre ningún puerto.
   - **Tailscale**: escucha solo en la interfaz de Tailscale (`100.64/10`). Está cifrado y reservado a tu tailnet.
4. Con **Red local** o **Tailscale** aparecen un **código de 6 dígitos** y un **código QR** con el enlace. Escanea el QR o escribe el código en el navegador del otro dispositivo. El código cambia cada vez que se apaga o reinicia el panel; el QR solo hace falta la primera vez.
5. **Copiar enlace** copia la URL y **Abrir aquí** la abre en el navegador del equipo.

El panel se puede apagar en caliente con el mismo interruptor. Los cambios de puerto o alcance reinician el servidor al momento. Los ajustes se guardan en `settings.json`.

Los dispositivos emparejados aparecen en la misma pantalla con **Revocar**. La sesión dura 30 días o hasta revocarla; en `panel_devices.json` solo se guarda el nombre saneado, las fechas y el hash SHA-256 de la cookie, nunca el token en claro.

## Qué muestra

- **Historial**: filtros de 7 días, 30 días o todo; búsqueda por misión, id o fuente; filtro por fuente; resumen y actividad; mapa del último vuelo con GPS; últimas misiones e incidencias recientes.
- **Vuelo**: recorrido sobre una rejilla, métricas, cursor común sobre mapa y gráficas, telemetría del instante, incidencias y archivos descargables.
- **Reproductor**: vídeo MP4 limpio o con HUD si la misión lo tiene, con `Range` para avanzar y retroceder; si no hay vídeo, reproduce la telemetría sobre el mapa.
- **Gráficas**: altitud, batería y antigüedad de telemetría a tamaño grande, con el mismo cursor.
- **Mapa**: recorrido del último vuelo con GPS y acceso a las misiones.
- **Descargas**: solo JSON, CSV, PDF, GeoJSON y los MP4 de la misión que ya existan en la carpeta de vuelos. El panel no genera informes ni modifica la carpeta.

El panel **no vuela, no graba, no cambia ajustes del dron y no escribe en la carpeta de vuelos**. La interfaz web está en español en la 1.7.0; la app traduce los ajustes del panel a los siete idiomas.

## Seguridad

- Escucha en loopback por defecto; **Red local** y **Tailscale** son opt-in explícitos.
- Cookie de sesión `HttpOnly; SameSite=Strict` con caducidad de 30 días; los tokens se guardan solo como hash SHA-256.
- Emparejamiento con código de 6 dígitos, comparación en tiempo constante y límite de 5 intentos por minuto y dirección IP.
- El servidor HTTP es propio, sin framework, sin shell y sin conexiones salientes. Solo sirve las rutas de la API y los archivos estáticos incluidos.
- Cabeceras `Content-Security-Policy` estricta (`script-src 'self'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` y `Cache-Control: no-store`.
- Las descargas usan una lista blanca de tipos y una comprobación canónica de que el archivo queda dentro de la carpeta de vuelos.
- Los registros del panel (`web` en el registro técnico) no incluyen tokens, códigos de emparejamiento, nombres de red ni coordenadas.

## Límites de la 1.7.0

- Sin nube ni SaaS: no hay sincronización entre equipos, cuentas ni acceso desde fuera de la red local o la tailnet de Tailscale. Una sincronización opcional (por ejemplo WebDAV/Nextcloud o Syncthing) queda para una versión posterior.
- Sin HTTPS propio en **Red local**: el tráfico va en claro dentro de la red de confianza. Para redes ajenas usa **Tailscale** o limita el alcance a **Solo este equipo**.
- Solo lectura: no hay mando, despegue, grabación ni cambio de ajustes desde el navegador.
- El PDF y el GeoJSON deben existir ya en la misión; si faltan, el panel avisa y remite a la app para generarlos.
- El vídeo requiere que la misión tenga `clean.mp4` o `hud.mp4`; las misiones antiguas o los CSV sueltos muestran solo telemetría.
- El panel no se ha probado con hardware físico ni con una tailnet real en esta versión; las pruebas cubren el servidor, la seguridad, el emparejamiento, el rango de vídeo y la interfaz en navegador con el perfil aislado del proyecto.
