# Panel web local y en la nube

Cometa incluye un panel web **local y de solo lectura** para consultar vuelos, rutas, gráficas, vídeos y una galería de fotos y avistamientos desde el navegador del propio equipo o de un móvil, tableta u ordenador de la red. El panel local no tiene cuentas ni servicio externo: solo lee la carpeta de vuelos configurada en Cometa.

Además, de forma **opcional e independiente**, existe **Cometapp Cloud**: una cuenta en `app.cometapp.org` donde la app sincroniza una copia de tus vuelos para verlos desde cualquier navegador. El panel local sigue funcionando igual y la copia local no se toca. Se activa en **Ajustes → Sistema → Panel en la nube**; guía completa en [Cometapp Cloud](COMETAPP-CLOUD.md).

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

El panel tiene cuatro destinos en el lateral: **Historial**, **Vuelo**, **Galería** y **Cuenta y nube**. En el teléfono la barra inferior muestra los mismos cuatro destinos; el cajón lateral conserva la búsqueda, las fuentes y la sesión.

- **Historial**: filtros de 7 días, 30 días o todo (en el teléfono, hoja de filtros con rango y fuente); búsqueda por misión, id o fuente; filtro por fuente; resumen y actividad; **mapa con los recorridos de todos los vuelos** (el último seleccionado en azul, cada trazo abre su vuelo); últimas misiones e incidencias recientes; batería mínima; y **cabina en vivo** de solo lectura cuando la app está abierta.
- **Vuelo**: recorrido sobre una rejilla, métricas, cursor común sobre mapa y gráficas, telemetría del instante, incidencias y archivos. El vídeo de la misión (limpio o HUD, con `Range`) ocupa su tarjeta cuando existe; la fila MP4 indica «no generado · se genera en la app» cuando falta. **Comparar** superpone altitud y batería de otra misión en la misma escala y con el cursor común.
- **Galería**: tres estantes en una sola vista: **vídeos** de misión (limpio o HUD sobre el reproductor HTML5 con HTTP Range de `/api/file/...`, doble archivo si existe), **fotos** `foto-*.png` de la carpeta de vuelos y **avistamientos** guardados (`NNN.png`, miniatura y JSON). Filtros 7 d / 30 d / Todo y por fuente. La ficha se abre a pantalla oscura con la imagen o el vídeo, metadatos, confianza y modelo del avistamiento, coordenada, y un enlace a su vuelo cuando lo tiene. La cuadrícula solo muestra hora y misión; la coordenada precisa sale en la ficha.
- **Cabina en vivo**: tarjeta del Historial con batería, enlace, viento y aviso de ENAIRE mientras la app está abierta (`GET /api/live`). Sin botones de vuelo, sin sticks y sin SEGURO.
- **Descargas**: solo JSON, CSV, PDF, GeoJSON y los MP4 de la misión que ya existan en la carpeta de vuelos. El panel no genera informes ni modifica la carpeta.

El panel **no vuela, no graba, no cambia ajustes del dron y no escribe en la carpeta de vuelos**. La etiqueta BETA pertenece al Autopilot de la app, no al panel. La interfaz web sigue el idioma del navegador (inglés o español, o `?lang=`); la app traduce los ajustes del panel a los siete idiomas.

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

## Novedades del panel (1.9.0)

- **Cuenta y cuota.** En la nube, la cabecera lateral muestra avatar con iniciales, correo y barra de cuota (usado / 1 GiB) que se refresca al volver a la pestaña; **Cerrar sesión** y **Eliminar cuenta** (con confirmación propia) quedan en la ficha de sesión.
- **Historial más útil.** Gráfica real de actividad de los últimos 14 días, ordenación por fecha, duración, distancia, altitud o batería, chips de filtros activos con limpieza rápida, colores de batería y tarjetas de incidencia que abren el vuelo en ese instante.
- **Vuelo.** Cursor arrastrable sobre las gráficas, coordenadas y altitud del cursor sobre el mapa, etiquetas de Inicio/Fin, atajos de teclado (`←/→` 1 s, `Mayús` 5 s, `Inicio/Fin`, `Espacio` reproducir) y estados de error con reintento.
- **Galería.** Filtro de fuente en escritorio, navegación anterior/siguiente en la ficha (también con flechas), contador, descarga del original y copia de coordenadas en avistamientos.
- **Navegación y accesibilidad.** Barra de progreso, botón de actualizar, atajos `/` (buscar), `1/2/3/4` y `g+h/v/a/c` (secciones), `?` (ayuda), foco atrapado en diálogos, `aria-current` en la navegación, enlace para saltar al contenido y respeto por `prefers-reduced-motion`.
- **Sin conexión.** Aviso al perder/recuperar conexión, tarjetas de error con **Reintentar** y refresco silencioso de la sesión.

## Rediseño Cometa OS

La interfaz local y la nube comparten un mismo tema **Cometa OS**: fondo negro puro (`#000`), superficies `#0b0b0b`, naranja Flare (`#ff5a2a`) para acción y foco, blanco cálido (`#f7f6f2`) para texto, y Big Shoulders Display para titulares junto a Inter y Geist Mono para datos. No cambia ninguna ruta de la API ni el modelo de seguridad.

- **Acceso.** Pantalla partida con el relato del modo (panel local o Cometapp Cloud), pasos numerados y tarjeta tipo pase con el código de emparejamiento (6 dígitos en local, Google/GitHub y código de 8 en la nube).
- **Cuenta y nube.** Nuevo destino `#/cuenta`: identidad y sesión, cuota real en la nube (usado / 1 GiB), privacidad y reglas, cómo se sincroniza la copia, y acciones de **Cerrar sesión** / **Eliminar cuenta**. El borrado de cuenta exige escribir `ELIMINAR` para habilitar el botón. En el panel local muestra el alcance (`local`, `lan` o `tailscale`) y **Desconectar**.
- **Historia del vuelo.** La vista de vuelo sustituye la lista de incidencias por una línea temporal con despegue, incidencias y aterrizaje; cada hito mueve el cursor común de mapa y gráficas.
- **Navegación.** Cuatro destinos (Historial, Vuelo, Galería, Cuenta y nube) con iconos SVG locales, barra inferior de cuatro pestañas en móvil y cajón lateral con búsqueda, fuentes y sesión.
- **Animaciones.** Entrada de vista escalonada, dibujo de la ruta, pulso de cabina en vivo, apertura de modales y hoja inferior, y aviso de toasts. Todo con `prefers-reduced-motion` y hover limitado a punteros finos.
- **Fuente de titulares.** `crates/cometa/assets/fonts/BigShouldersDisplay.woff2` se embebe en la app local (`/fonts/BigShouldersDisplay.woff2`) y `cloud/app/scripts/assets.mjs` la copia al Worker de la nube. La CSP no cambia: no hay scripts, estilos ni fuentes externas.

## Límites de la 1.12.0

- El panel local no tiene nube ni cuentas: no sincroniza entre equipos ni sale de la red local o la tailnet de Tailscale. Para ver los vuelos desde cualquier navegador con tu cuenta usa **Cometapp Cloud** (opcional; [guía](COMETAPP-CLOUD.md)).
- Sin HTTPS propio en **Red local**: el tráfico va en claro dentro de la red de confianza. Para redes ajenas usa **Tailscale** o limita el alcance a **Solo este equipo**.
- Solo lectura: no hay mando, despegue, grabación ni cambio de ajustes desde el navegador.
- El PDF y el GeoJSON deben existir ya en la misión; si faltan, el panel avisa y remite a la app para generarlos.
- El vídeo requiere que la misión tenga `clean.mp4` o `hud.mp4`; las misiones antiguas, las grabaciones parciales o los CSV sueltos muestran solo telemetría o fila pendiente.
- La galería no calcula miniaturas de vídeo en el servidor: la tarjeta de vídeo es una ficha con reproducir y duración; el vídeo se reproduce en la ficha a pantalla oscura.
- El catálogo recorre las misiones y adjunta sus medios por vuelo; con archivos muy grandes puede tardar unos segundos. No hay caché entre peticiones en esta versión.
- El panel no se ha probado con hardware físico ni con una tailnet real en esta versión; las pruebas cubren el servidor, la seguridad, el emparejamiento, el rango de vídeo, el catálogo de medios y una comprobación puntual de la interfaz en navegador con datos sintéticos (no es una suite versionada del repo).
