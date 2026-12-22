# Cometapp Cloud (panel en la nube)

Cometapp Cloud añade un panel **opcional y privado** en `https://app.cometapp.org` y una web pública en `https://cometapp.org`. La app de escritorio sigue funcionando en local exactamente igual; la nube es un interruptor aparte en **Ajustes → Sistema → Panel en la nube**.

La nube **no vuela, no graba, no cambia ajustes del dron y no escribe en la carpeta local de vuelos**. Solo recibe una copia de lo que la app ya tiene en su carpeta de vuelos.

## Uso desde la app

1. Abre **Ajustes → Sistema → Panel en la nube**.
2. Activa **Sincronizar con Cometapp Cloud**.
3. Pulsa **Crear cuenta o iniciar sesión**. La app muestra un código de 8 caracteres y abre `app.cometapp.org`; entra con Google o GitHub y confirma el código en esa página.
4. La app guarda el token del equipo en su carpeta de configuración privada (`cloud_account.json`, permisos de propietario). No se guarda ninguna contraseña.
5. Elige qué incluir: historial, rutas, gráficas y ficheros descargables (siempre); vídeos MP4; fotos; avistamientos. La sincronización automática se activa al cambiar la carpeta de vuelos (con 10 s de margen) o a mano con **Sincronizar ahora**.
6. **Abrir panel en la nube** abre `app.cometapp.org` en el navegador. **Desvincular** revoca el token de este equipo y borra la copia local de la credencial. Si ya no tienes el equipo, desvincúlalo desde **Cuenta → Equipos vinculados** en el panel web.

Durante una subida, **Cancelar** pausa la sincronización de archivos durante esta sesión. Para reanudarla pulsa **Sincronizar ahora**. Los archivos que ya llegaron se conservan. Para detener también el envío de la cabina, desactiva **Sincronizar con Cometapp Cloud**. Si falla un intento automático, el panel conserva la fecha de la última sincronización correcta e indica cuándo volverá a intentarlo.

En la web, **Cargar más** amplía la lista de vuelos disponibles para comparar. En **Galería** puedes revisar los avistamientos que superan el umbral por un máximo de diez puntos porcentuales, incluidos los que coinciden con él. Con un umbral del 60 %, el filtro muestra desde el 60 % hasta el 70 %.

La **cabina en vivo** se envía mientras la app está abierta y la opción está activa (cada 3 s: etapa, método, batería, enlace, viento, ENAIRE). El navegador la muestra en el Historial con el mismo formato que el panel local.

## Qué se sube

La app exporta los mismos datos que sirve el panel local:

- `index.json`: resumen de misiones e incidencias recientes.
- `media.json`: catálogo de vídeos, fotos y avistamientos (filtrado según lo que elijas incluir).
- `m/<id>.json`: detalle de cada vuelo (muestras, ruta, incidencias, ficheros, vídeos).
- `api/file/<id>/<tipo>`: JSON, CSV, PDF, GeoJSON y MP4 de misión (`video-clean`, `video-hud`).
- `api/media/photo/<archivo>` y `api/media/sighting/<sesión>/<id>[/mini]`: fotos y avistamientos.

Las subidas pequeñas van directas (hasta 20 MiB desde la app); los archivos mayores usan subida multiparte en trozos de 20 MiB. El Worker admite hasta 90 MiB por petición y 1 GiB por archivo.

## Cuenta y seguridad

- Acceso con **GitHub** o **Google** (OAuth). La sesión del navegador va en una cookie `HttpOnly; SameSite=Lax` (y `Secure` en HTTPS) de 30 días; en la base de datos solo se guarda el hash SHA-256 del token.
- El equipo de escritorio usa el flujo de **código de dispositivo** (`/device.html`): el token de equipo es un bearer de 1 año, revocable desde el propio equipo o desde la app. El token se genera en el momento del intercambio y en la base de datos solo se guarda su hash SHA-256; nunca se almacena en claro.
- Los endpoints de inicio de sesión y vinculación (`/auth/*`, `/api/device/start`, `/api/device/poll`) tienen límite de peticiones por IP (hash SHA-256, ventana de 10 minutos) y el dominio fuerza HTTPS con HSTS (`max-age=15552000`, `includeSubDomains`).
- Los vuelos y medios son privados: cada petición del panel exige sesión y cada objeto se guarda bajo `u/<id>/`, así que una cuenta nunca puede leer los archivos de otra.
- Las rutas de escritura exigen mismo origen (o ausencia de `Origin` en clientes de escritorio con bearer) y las rutas de sincronización solo aceptan bearer de equipo.
- Límites orientativos: **1 GiB por cuenta** y **10,2 GB en total** (dentro de la cuota incluida de R2 de 10 GB). Los MP4 consumen la mayor parte de la cuota. Las subidas directas y multiparte se contabilizan por bytes reales en R2, no por el tamaño declarado por el cliente.
- **Eliminar vuelo de la nube** quita el vuelo, los informes y las grabaciones. Las fotos y los avistamientos quedan en la galería. Desde la galería puedes borrar cada imagen o el vídeo con todas sus versiones. La eliminación requiere confirmación y conserva los originales locales. La cuenta recuerda los identificadores eliminados para que otro equipo no vuelva a subirlos automáticamente.
- Cada equipo aporta sus vuelos al historial común. Una carpeta vacía conserva lo que hayan aportado los demás. En **Cuenta y nube** puedes comprobar la última sincronización completada por cada dispositivo. Al reiniciar, si la sincronización automática sigue habilitada, se vuelve a comparar la carpeta con la nube. Las peticiones que ya se enviaron pueden terminar tras desactivar la sincronización.
- **Eliminar cuenta** en el panel (o `DELETE /api/account` con sesión de navegador) borra los objetos R2, los dispositivos, las sesiones y la cuenta. En la interfaz, el botón de la vista **Cuenta y nube** se habilita solo tras escribir `ELIMINAR` para confirmar. La nube es una copia acumulativa: borrar un vuelo en la carpeta local no borra su copia subida; para vaciarla se elimina la cuenta o se pide por correo.
- Si entras con Google y con GitHub usando el **mismo correo verificado**, ambas identidades se vinculan a una sola cuenta (misma cuota y mismos vuelos). Un correo no verificado o distinto crea otra cuenta.

## Web pública

`https://cometapp.org` y `https://www.cometapp.org` sirven la web estática de Cometa (Worker `cometa-site` con Static Assets). La web enlaza al panel (`https://app.cometapp.org`) y publica las páginas de privacidad y términos que se muestran en el consentimiento de Google.

## Arquitectura

| Pieza | Recurso Cloudflare | Uso |
| --- | --- | --- |
| `cloud/site` | Worker `cometa-site` (solo assets) | Web pública en `cometapp.org` y `www` |
| `cloud/app` | Worker `cometa-app` (assets + API) | Panel y API en `app.cometapp.org` |
| `cometa-cloud` | D1 | Usuarios e identidades OAuth, sesiones, dispositivos, códigos de vinculación, cuotas y cabina en vivo |
| `cometa-media` | R2 (privado) | Manifiesto, JSON exportados y medios de cada usuario |

El Worker no genera vuelos ni gráficas: el trabajo pesado lo hace Rust en la app y el Worker sirve JSON y medios ya calculados, con soporte de `Range` para vídeo. El frontend del panel es el mismo de `crates/cometa/assets/web` (compartido con el panel local).

El panel web (local y nube) usa el tema **Cometa OS** (negro puro, naranja Flare y blanco; Big Shoulders Display, Inter y Geist Mono) e incluye barra de progreso, vista **Cuenta y nube** con identidad, cuota real y borrado con confirmación escrita, filtros con chips y ordenación de misiones, actividad diaria real, cabina en vivo con batería y frescura, historia del vuelo en línea temporal, cursor arrastrable en gráficas y mapa con coordenadas, atajos de teclado (`/`, `1/2/3/4`, `g+h/v/a/c`, `←/→`, `Espacio`, `?`), galería con navegación anterior/siguiente y descarga, y manejo de errores/offline.

## Estado del despliegue

Ver [`cloud/README.md`](../cloud/README.md) para los pasos de despliegue, secretos OAuth y comprobaciones. En resumen:

- `cloud/site` está desplegado en `cometapp.org` y `www.cometapp.org`; incluye páginas públicas de [privacidad](https://cometapp.org/privacy/) y [términos](https://cometapp.org/terms/).
- `cloud/app` está desplegado en `app.cometapp.org` con D1 `cometa-cloud` migrada y R2 `cometa-media` activo (Workers Paid y R2 activados en la cuenta).
- El acceso con **Google** (app OAuth en producción, con pantalla de consentimiento y dominios autorizados) y con **GitHub** está configurado y probado de extremo a extremo: login, vinculación por código de dispositivo, subida, manifiesto, descarga con `Range` y cabina en vivo.
- En desarrollo local se puede usar `/auth/dev` con `DEV_LOGIN_EMAIL` en `.dev.vars`; nunca debe configurarse en producción (`/auth/dev` devuelve 404 sin él).
