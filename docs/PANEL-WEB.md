# Panel web local

Cometa 1.8.0 incluye un panel web **local y de solo lectura** para consultar vuelos, rutas, gráficas, vídeos y una galería de fotos y avistamientos desde el navegador del propio equipo o de un móvil, tableta u ordenador de la red. No hay cuentas, nube ni servicio externo: el panel solo lee la carpeta de vuelos configurada en Cometa.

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

El panel tiene tres destinos en el lateral: **Historial**, **Vuelo** y **Galería**. En el teléfono la barra inferior tiene dos pestañas (Historial y Vuelo); Galería se abre desde el cajón lateral, junto con la búsqueda, las fuentes y la sesión.

- **Historial**: filtros de 7 días, 30 días o todo (en el teléfono, hoja de filtros con rango y fuente); búsqueda por misión, id o fuente; filtro por fuente; resumen y actividad; **mapa con los recorridos de todos los vuelos** (el último seleccionado en azul, cada trazo abre su vuelo); últimas misiones e incidencias recientes; batería mínima; y **cabina en vivo** de solo lectura cuando la app está abierta.
- **Vuelo**: recorrido sobre una rejilla, métricas, cursor común sobre mapa y gráficas, telemetría del instante, incidencias y archivos. El vídeo de la misión (limpio o HUD, con `Range`) ocupa su tarjeta cuando existe; la fila MP4 indica «no generado · se genera en la app» cuando falta. **Comparar** superpone altitud y batería de otra misión en la misma escala y con el cursor común.
- **Galería**: tres estantes en una sola vista: **vídeos** de misión (limpio o HUD sobre el reproductor HTML5 con HTTP Range de `/api/file/...`, doble archivo si existe), **fotos** `foto-*.png` de la carpeta de vuelos y **avistamientos** guardados (`NNN.png`, miniatura y JSON). Filtros 7 d / 30 d / Todo y por fuente. La ficha se abre a pantalla oscura con la imagen o el vídeo, metadatos, confianza y modelo del avistamiento, coordenada, y un enlace a su vuelo cuando lo tiene. La cuadrícula solo muestra hora y misión; la coordenada precisa sale en la ficha.
- **Cabina en vivo**: tarjeta del Historial con batería, enlace, viento y aviso de ENAIRE mientras la app está abierta (`GET /api/live`). Sin botones de vuelo, sin sticks y sin SEGURO.
- **Descargas**: solo JSON, CSV, PDF, GeoJSON y los MP4 de la misión que ya existan en la carpeta de vuelos. El panel no genera informes ni modifica la carpeta.

El panel **no vuela, no graba, no cambia ajustes del dron y no escribe en la carpeta de vuelos**. La etiqueta BETA pertenece al Autopilot de la app, no al panel. La interfaz web está en español; la app traduce los ajustes del panel a los siete idiomas.

## Catálogo de medios

`GET /api/media` (misma sesión y emparejamiento que el resto de la API) devuelve `{ items, counts, total }` con los vídeos, fotos y avistamientos de la carpeta de vuelos. Cada elemento enlaza a su misión cuando el diario lo reconoce por tiempo.

- Las fotos (`foto-YYYYMMDD-HHMMSS-mmm.png`) se sirven en `GET /api/media/photo/<archivo>`.
- Los avistamientos se sirven en `GET /api/media/sighting/<sesión>/<id>` (completa) y `.../mini` (miniatura).
- Los vídeos reutilizan las rutas existentes `/api/file/<misión>/video-clean` y `/api/file/<misión>/video-hud` con `Range`.

Todas las rutas vuelven a comprobar la contención canónica dentro de la carpeta de vuelos y un patrón de nombre estricto; cualquier intento de salir de la carpeta devuelve 400 o 404. Un JSON de avistamiento sin su PNG no entra en el catálogo.

## Seguridad

- Escucha en loopback por defecto; **Red local** y **Tailscale** son opt-in explícitos.
- Cookie de sesión `HttpOnly; SameSite=Strict` con caducidad de 30 días; los tokens se guardan solo como hash SHA-256.
- Emparejamiento con código de 6 dígitos, comparación en tiempo constante y límite de 5 intentos por minuto y dirección IP.
- El servidor HTTP es propio, sin framework, sin shell y sin conexiones salientes. Solo sirve las rutas de la API y los archivos estáticos incluidos.
- Cabeceras `Content-Security-Policy` estricta (`script-src 'self'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer` y `Cache-Control: no-store`.
- Las descargas y las imágenes usan lista blanca de tipos y una comprobación canónica de que el archivo queda dentro de la carpeta de vuelos.
- Los registros del panel (`web` en el registro técnico) no incluyen tokens, códigos de emparejamiento, nombres de red ni coordenadas.

## Límites de la 1.8.0

- Sin nube ni SaaS: no hay sincronización entre equipos, cuentas ni acceso desde fuera de la red local o la tailnet de Tailscale. Una sincronización opcional (por ejemplo WebDAV/Nextcloud o Syncthing) queda para una versión posterior.
- Sin HTTPS propio en **Red local**: el tráfico va en claro dentro de la red de confianza. Para redes ajenas usa **Tailscale** o limita el alcance a **Solo este equipo**.
- Solo lectura: no hay mando, despegue, grabación ni cambio de ajustes desde el navegador.
- El PDF y el GeoJSON deben existir ya en la misión; si faltan, el panel avisa y remite a la app para generarlos.
- El vídeo requiere que la misión tenga `clean.mp4` o `hud.mp4`; las misiones antiguas, las grabaciones parciales o los CSV sueltos muestran solo telemetría o fila pendiente.
- La galería no calcula miniaturas de vídeo en el servidor: la tarjeta de vídeo es una ficha con reproducir y duración; el vídeo se reproduce en la ficha a pantalla oscura.
- El catálogo recorre las misiones y adjunta sus medios por vuelo; con archivos muy grandes puede tardar unos segundos. No hay caché entre peticiones en esta versión.
- El panel no se ha probado con hardware físico ni con una tailnet real en esta versión; las pruebas cubren el servidor, la seguridad, el emparejamiento, el rango de vídeo, el catálogo de medios y una comprobación puntual de la interfaz en navegador con datos sintéticos (no es una suite versionada del repo).
