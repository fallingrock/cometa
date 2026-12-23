# Panel web

El panel web es una página **de solo lectura** que sirve tu propio equipo para ver vuelos, recorridos, gráficas, vídeos y fotos desde un navegador. No tiene cuentas ni servicio externo. No vuela, no graba, no cambia ajustes y no escribe en la carpeta de vuelos.

Para verlos desde cualquier sitio con una cuenta está la [copia en la nube](COMETAPP-CLOUD.md), que es aparte y opcional.

## Encenderlo

En **Ajustes › Panel web y nube**:

1. Enciende **Panel web**. Está apagado hasta que lo enciendes.
2. En **Quién puede entrar**, elige:
   - **Este equipo**: solo se abre en este ordenador, sin código. Es lo inicial.
   - **Red local**: los aparatos de tu red, con un código de 6 dígitos. Windows puede pedir que permitas la conexión. No se abre ningún puerto en el router.
   - **Tailscale**: solo los equipos de tu red privada de Tailscale, con el código.
3. **Puerto**: 8090 si no lo cambias; admite de 1024 a 65535.

Debajo sale la **Dirección del panel**, con **Abrir aquí** y **Copiar**. Si pone **El panel no se ha podido abrir**, lo más probable es que el puerto esté ocupado: cambia de puerto.

## Conectar un móvil o tableta

Con **Red local** o **Tailscale**, pulsa **Conectar un móvil o tableta**. Escanea el código QR, o abre la dirección en el otro aparato y escribe los 6 dígitos. El código cambia cada vez que se apaga o reinicia el panel.

Los emparejados salen en **Aparatos con acceso**, con **Quitar el acceso**. La sesión dura 30 días o hasta que la quites.

## Qué se ve

- **Historial**: tus vuelos con filtros de fecha y fuente, búsqueda, actividad, mapa con todos los recorridos, incidencias recientes y una tarjeta en vivo (batería, enlace, viento y aviso de ENAIRE) mientras Cometa está abierto.
- **Vuelo**: recorrido, datos, gráficas con un cursor común, incidencias, vídeo si la misión lo tiene y **Comparar con…** otro vuelo.
- **Galería**: vídeos, fotos y avistamientos.
- **Cuenta y nube**: quién está conectado y **Desconectar**.

Se descargan JSON, CSV, PDF, GeoJSON y MP4 que **ya existan** en la carpeta de vuelos. El panel no los genera: crea el PDF y el GeoJSON desde la aplicación ([revisar un vuelo](flight-review.md)). La página está en español o inglés según el navegador (`?lang=en` o `?lang=es`).

## Seguridad

- Cookie de sesión `HttpOnly; SameSite=Strict`. En `panel_devices.json` se guardan el nombre del aparato, las fechas y el hash SHA-256 de la sesión, nunca el token.
- El emparejamiento admite 5 intentos por minuto y dirección IP.
- El servidor solo sirve sus propias rutas y archivos de la carpeta de vuelos, con lista de tipos y comprobación de ruta. No hace conexiones salientes y manda cabeceras de seguridad estrictas (`Content-Security-Policy`, `X-Frame-Options: DENY`, `Cache-Control: no-store`, entre otras).
- El registro técnico del panel no guarda tokens, códigos, nombres de red ni coordenadas.
- **En Red local el tráfico va sin cifrar (HTTP).** Úsalo solo en una red de confianza; si no, **Tailscale** o **Este equipo**.

## Qué no está probado

El panel no se ha probado con un dron real ni con una tailnet real: las pruebas cubren el servidor, la seguridad, el emparejamiento, el vídeo y el catálogo de medios, con datos inventados.
