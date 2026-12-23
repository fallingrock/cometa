# Security policy

[En castellano](#en-castellano)

Cometa accepts software security reports and flight-safety reports through [GitHub private vulnerability reporting](https://github.com/josete734/cometa/security/advisories/new). Only the latest [stable release](https://github.com/josete734/cometa/releases/latest) receives fixes. This is a one-person project, so there is no guaranteed response time; flight-safety reports go first. Please don’t open a public issue before there is a fix.

## What to report

A flight-safety problem is anything that can make **the drone move without the operator meaning it**, or that **disables a protection**:

- sticks, takeoff or return home sent while **Safe mode** is on (Cometa always starts in it; only the simulator starts without it);
- skipping the neutral wait (0.25 s with sticks centred and buttons released);
- taking off without GPS or a home point without the on-screen confirmation;
- a failsafe (lost link, low battery, geofence, lost controller) that fails or is disabled;
- a command sent without the operator, or different from what the screen shows;
- the simulator, the assistant or Vision sending flight commands. By design they never do;
- the updater installing something that does not match its signature, or updating with a drone connected.

Also the usual ones: code execution, leaked credentials (drone Wi-Fi, assistant API keys, stream key), reaching the interface or the web panel without permission, or personal data in logs or diagnostics.

Include the version (**Settings › System**), what you expected, what happened, how to reproduce it and whether it was on a simulator, a bench or real hardware. **Settings › Log** gives a redacted diagnostic. Remove passwords, keys and real flight positions.

## The interface

The window shows a local page that Cometa serves itself. **That page can fly the drone**, so:

- it listens on `127.0.0.1` only, on a random port;
- the address carries a 256-bit secret that only the window knows. Without it every request gets 404. `Host` and origin are checked too, and release builds never log the address;
- the content security policy blocks loading anything from outside;
- there is one page at a time: a second one takes the link from the first;
- a page that stops responding holds no key: the axes go back to neutral;
- the page never receives disk paths, keys or passwords.

Anyone who can run code as your user can read your data and control the app. Protect your account.

The optional **web panel** is a different server: read-only, off by default, with its own pairing code for other devices. On the local network it has no HTTPS. See the [web panel guide](docs/PANEL-WEB.md) (Spanish). Streaming only reaches `rtmp://127.0.0.1`.

## Updates

Cometa checks the latest stable GitHub release at startup, on Windows and Mac (your IP address is sent; turn it off under **Settings › System**). On Windows, before replacing anything it verifies an Ed25519 signature over the SHA-256 file with the key built into the app, that it names that file and version, and that the executable matches. It replaces the executable only and is blocked while a drone is connected. The Windows executables have no Authenticode signature. The [Mac app](docs/macos.md) is signed with Developer ID and notarized; updates there are manual.

## Known limits

- Only the DJI Neo has been used with a real drone, on the ground and with earlier versions. Failsafes have been tested on a simulated bench (`cometa --firefight`), not in free flight.
- On the DJI Neo and over ELRS, landing is a sustained minimum-throttle descent, not a landing command. Over MAVLink it is the autopilot’s own landing command, tested only against a simulator. Cometa does not guarantee a landing. On the Neo, **Land now** also sends the drone’s forced-landing commands, untested in flight.
- [What has been tested on each link](docs/COMPATIBILITY.md).

## Your data

Flight files can hold precise positions, photos and video. Check them before sharing. The flight log can be turned off in **Flights**, under **Log and recovery**; recording, photos and sightings are separate. Map downloads tell the map service which area you asked for. An online assistant sends your question and only what you allow under **What it can see**. On Windows, assistant keys, drone Wi-Fi credentials, the Bluetooth identity and the cloud copy permission are protected with DPAPI. On Mac they are stored unencrypted with 0600 permissions.

## En castellano

Los problemas de seguridad del software y de seguridad de vuelo se comunican por el [informe privado de vulnerabilidades de GitHub](https://github.com/josete734/cometa/security/advisories/new). Solo se corrige la última [versión estable](https://github.com/josete734/cometa/releases/latest). Lo mantiene una persona, así que no hay plazo de respuesta garantizado; los fallos de vuelo van primero. No abras un issue público antes de que haya corrección.

### Qué comunicar

Es un fallo de seguridad de vuelo todo lo que pueda hacer que **el dron se mueva sin que el operador lo quiera**, o que **anule una protección**:

- palancas, despegue o vuelta a casa con **Seguro** puesto (Cometa arranca siempre así; solo el simulador no);
- saltarse la espera en neutro (0,25 s con palancas centradas y botones sueltos);
- despegar sin GPS o sin punto de casa sin la confirmación en pantalla;
- un failsafe (enlace perdido, batería baja, geocerca, mando desconectado) que falla o se desactiva;
- una orden enviada sin el operador, o distinta de lo que muestra la pantalla;
- que el simulador, el asistente o Visión envíen órdenes de vuelo. Por diseño nunca lo hacen;
- que el actualizador instale algo que no coincide con su firma, o actualice con un dron conectado.

También los de siempre: ejecución de código, fuga de credenciales (Wi-Fi del dron, claves del asistente, clave de emisión), acceso a la interfaz o al panel web sin permiso, o datos personales en registros y diagnósticos.

Incluye la versión (**Ajustes › Sistema**), qué esperabas, qué pasó, cómo reproducirlo y si fue en el simulador, en banco o con equipo real. En **Ajustes › Registro** tienes un diagnóstico sin datos sensibles. Quita contraseñas, claves y coordenadas reales.

### La interfaz

La ventana enseña una página local que sirve la propia Cometa. **Esa página puede volar el dron**, por eso:

- solo escucha en `127.0.0.1`, en un puerto al azar;
- la dirección lleva un secreto de 256 bits que solo conoce la ventana. Sin él todo responde 404. Se comprueban también el `Host` y el origen, y las versiones publicadas nunca escriben la dirección en el registro;
- la política de contenidos impide cargar nada de fuera;
- hay una sola página a la vez: una segunda le quita el enlace a la primera;
- una página que deja de responder no sujeta ninguna tecla: los ejes vuelven a neutro;
- la página no recibe rutas del disco, claves ni contraseñas.

Quien pueda ejecutar código con tu usuario puede leer tus datos y manejar la aplicación. Protege tu cuenta.

El **panel web**, opcional, es otro servidor: de solo lectura, apagado por defecto y con su código para emparejar otros aparatos. En la red local va sin HTTPS. [Guía del panel web](docs/PANEL-WEB.md). La emisión solo llega a `rtmp://127.0.0.1`.

### Actualizaciones

Cometa consulta al arrancar la última versión estable en GitHub, en Windows y en Mac (se envía tu IP; se apaga en **Ajustes › Sistema**). En Windows, antes de sustituir nada verifica la firma Ed25519 del archivo de sumas con la clave que lleva dentro, que cubre ese archivo y esa versión, y que el ejecutable coincide. Solo cambia el ejecutable y está bloqueado con un dron conectado. Los ejecutables de Windows no llevan firma Authenticode. La [aplicación de Mac](docs/macos.md#instalación-en-mac) está firmada con Developer ID y notarizada; allí se actualiza a mano.

### Límites conocidos

- Solo el DJI Neo se ha usado con un dron real, en tierra y con versiones anteriores. Los failsafes se han probado en el banco simulado (`cometa --firefight`), no en vuelo libre.
- En el DJI Neo y con ELRS, aterrizar es un descenso sostenido a gas mínimo, no una orden de aterrizaje. Por MAVLink es la orden de aterrizaje del propio autopiloto, probada solo contra un simulador. Cometa no garantiza el aterrizaje. En el Neo, **Aterrizar ya** envía además las órdenes de aterrizaje forzado del dron, sin probar en vuelo.
- [Qué se ha probado en cada enlace](docs/DRIVERS.md).

### Tus datos

Los archivos de vuelo pueden contener posiciones precisas, fotos y vídeo: revísalos antes de compartirlos. El registro de vuelos se apaga en **Vuelos**, en **Registro y recuperación**; grabación, fotos y avistamientos van aparte. Al descargar un mapa, el servicio sabe qué zona pides. Un asistente en línea envía tu pregunta y solo lo que permitas en **Qué puede ver**. En Windows, las claves del asistente, las credenciales Wi-Fi del dron, la identidad Bluetooth y el permiso de la copia en la nube se protegen con DPAPI. En Mac se guardan sin cifrar, con permisos 0600.
