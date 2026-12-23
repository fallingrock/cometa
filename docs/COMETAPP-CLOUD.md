# Copia en la nube (Cometapp Cloud)

Cometapp Cloud guarda una copia **privada y opcional** de tus vuelos en `https://app.cometapp.org`, para verlos desde cualquier navegador. No vuela, no graba, no cambia ajustes del dron y no escribe en tu carpeta de vuelos. El [panel web local](PANEL-WEB.md) funciona igual, la uses o no.

## Vincular este equipo

1. En **Ajustes › Panel web y nube › Copia en la nube**, pulsa **Vincular este equipo**.
2. Aparece un código. Pulsa **Abrir la página**, entra con Google o GitHub y confirma el código.
3. De vuelta en Cometa, enciende el interruptor **Copia en la nube**, junto a tu cuenta.

No se guarda ninguna contraseña: solo un permiso para este equipo, en `cloud_account.json`. Hasta que no vinculas y enciendes la copia no sale nada.

## Qué se copia

| Interruptor | Qué hace | Al principio |
|---|---|---|
| **Copiar solo, al terminar cada vuelo** | Copia cuando cambia la carpeta de vuelos, tras 10 s | encendido |
| **Incluir los vídeos** | Los MP4 de las misiones | encendido |
| **Incluir las fotos** | Las fotos | encendido |
| **Incluir los avistamientos** | Los avistamientos | encendido |
| **Tarjeta en directo** | Mientras Cometa está abierto, envía cada 3 s la fase, el método de conexión, batería, enlace, viento y el aviso de espacio aéreo. No envía la posición | **apagado** |

El historial, los recorridos, las gráficas y los archivos de cada vuelo (JSON, CSV, PDF, GeoJSON) se copian siempre que la copia está encendida.

- **Copiar ahora** copia en el momento. **Parar la copia** detiene la subida y la copia automática hasta que pulses otra vez **Copiar ahora**. Lo ya subido se conserva.
- Si falla, sale el motivo y cuándo lo intentará de nuevo.
- **Abrir mi cuenta** abre el panel en el navegador.
- **Desvincular este equipo** retira el permiso y deja de copiar. Lo que está en tu cuenta se queda allí. Si ya no tienes el equipo, desvincúlalo desde la web, en **Cuenta y nube**.

## Espacio y borrado

- **1 GiB por cuenta.** El servicio entero tiene un límite de 10,2 GB, así que puede llenarse antes. Los vídeos son lo que más ocupa. Si algo no cabe, Cometa lo dice y no lo copia.
- Cada archivo puede medir como mucho 1 GiB.
- La nube es acumulativa: borrar un vuelo de tu carpeta no borra su copia.
- En la web, **Eliminar vuelo de la nube** quita el vuelo, sus informes y grabaciones; las fotos y avistamientos se borran uno a uno en la **Galería**. Los originales de tu equipo no se tocan, y lo borrado no se vuelve a subir desde otro equipo.
- **Eliminar cuenta** (pide escribir `ELIMINAR`) borra archivos, equipos, sesiones y cuenta.
- Varios equipos pueden alimentar la misma cuenta. Una carpeta vacía no borra lo de los demás.

## Cuenta y seguridad

- Acceso con **Google** o **GitHub**. Con el mismo correo verificado, las dos entradas van a la misma cuenta.
- La sesión del navegador dura 30 días y el permiso de un equipo, 1 año; los dos se pueden revocar. En la base de datos solo se guarda el hash SHA-256 de cada token.
- Cada cuenta tiene sus archivos aparte: ninguna puede leer los de otra.
- El inicio de sesión y la vinculación limitan las peticiones por IP, y el dominio obliga a usar HTTPS.

Las páginas de [privacidad](https://cometapp.org/privacy/) y [términos](https://cometapp.org/terms/) son públicas.

## Para quien la despliega

| Pieza | En Cloudflare | Para qué |
|---|---|---|
| `cloud/site` | Worker `cometa-site` | Web pública en `cometapp.org` |
| `cloud/app` | Worker `cometa-app` | Panel y API en `app.cometapp.org` |
| `cometa-cloud` | D1 | Cuentas, sesiones, equipos y cuotas |
| `cometa-media` | R2 privado | Los archivos de cada usuario |

El despliegue, los secretos y las comprobaciones están en [`cloud/README.md`](../cloud/README.md).
