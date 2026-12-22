# Tráfico ADS-B

**Cometa 1.13.4.** El tráfico aéreo es opt-in, informativo y está apagado por defecto. No es una autorización, no sustituye al piloto y no se pinta como zona verde ni como cielo libre. [English](#english).

## De dónde sale

En **F7 → Zonas UAS** puedes apuntar a un receptor local tipo readsb (`aircraft.json`). Solo se acepta `http` hacia loopback o la red local, sin redirecciones, sin usuario ni clave en la URL. El periodo previsto es 1 s, el tiempo de espera 1 s, y los topes son 2 MB y 2.000 aeronaves. Si no hay receptor, el estado es «receptor ausente». Tras 20 s sin datos nuevos se quitan los aviones del mapa y el estado pasa a «receptor rechazado». La demo no abre un socket.

La nube es otro interruptor. Solo `https://api.adsb.lol` en el puerto 443, y solo si lo activas. La clave se lee del fichero `traffic.key` en la carpeta de datos; no está en el programa, en los ajustes ni en la URL. Se rechazan OpenSky, adsb.fi, airplanes.live, HTTP hacia la nube, otro puerto y direcciones de metadatos de enlace local. Revisa las condiciones de uso y la licencia ODbL del proveedor antes de activarla.

## Cómo se lee

Alturas barométricas y geométricas se convierten de pies a metros, y la velocidad respecto al suelo de nudos a m/s. Sin QNH no se compara la altura barométrica con AMSL. Sin ondulación del geoide no se compara el elipsoide con el nivel del mar. Cometa todavía no obtiene QNH ni geoide, así que en la práctica la separación vertical no se conoce: se avisa solo por distancia horizontal (500 m «cerca», 1.500 m «atención») con el texto «altura desconocida». Se callan las aeronaves claramente lejos en vertical: más de 1.000 m por encima o por debajo de la altura propia si se conoce, o por encima de 5.500 m si no (se supone el dron cerca de un suelo entre −500 y 4.500 m). Espera avisos de más: un avión que pase varios miles de metros más arriba, pero por debajo de ese límite, también pita. Con QNH o geoide, la banda usa la separación vertical (300 m y 120 m).

Tierra, MLAT y TIS-B se muestran y no pitan. Un salto de posición por encima de 2 km/s se descarta; no se descarta por la velocidad declarada. La posición de más de 60 s no entra. El cursor de una repetición no pita.

El mapa muestra como mucho 40 símbolos. El contador conserva el total. El aviso es una frase fija: no es un permiso de vuelo.

## El pitido

Hay un solo pitido de tráfico, como mucho cada 15 s, para todos los blancos. Suena por debajo del aviso de enlace perdido: si el enlace ha caído, el tráfico no suena. No es el mismo tono que la pérdida de enlace.

## Qué no guarda

El tráfico no se escribe en el CSV, el PDF, el GeoJSON ni en F3. El registro no guarda la URL ni la clave.

## Qué falta por probar

Las pruebas de esta versión usan datos de ejemplo y un receptor simulado. No hay un vuelo con receptor ADS-B real ni una medición que autorice a usarlo como separación. Mira fuera y usa los servicios oficiales de tráfico.

## English

ADS-B is off until you opt in. It is information for the pilot. It is not a clearance, and Cometa never paints it green or “safe”.

**F7 → UAS zones** can poll a local readsb-style `aircraft.json`. Only plain `http` to loopback or the LAN is accepted, with no redirects and no user or key in the URL. The planned poll is 1 s, the timeout is 1 s, and the caps are 2 MB and 2,000 aircraft. With no receiver the status is “absent”. After 20 s without new data the aircraft are removed and the status turns to “rejected”. The demo opens no socket.

Cloud feed is a separate switch: `https://api.adsb.lol` on port 443 only, and only when you enable it. The key is read from the `traffic.key` file in the data folder; it is not in the binary, the settings or the URL. OpenSky, adsb.fi, airplanes.live, plain HTTP to the cloud, any other port, and link-local metadata addresses are rejected. Read the provider’s terms and ODbL notice before turning it on.

Barometric and geometric altitudes convert from feet, and ground speed from knots. Without QNH, barometric altitude is not compared with AMSL. Without a geoid undulation, ellipsoid height is not compared with mean sea level. Cometa has no QNH or geoid source yet, so in practice the vertical separation is unknown: the warning uses horizontal distance only (500 m “near”, 1,500 m “attention”) and says the height is unknown. Aircraft clearly far away vertically stay silent: more than 1,000 m above or below the drone height when it is known, or above 5,500 m otherwise (the drone is assumed close to ground between −500 and 4,500 m). Expect extra warnings: an aircraft a few thousand metres up, below that limit, also beeps. With QNH or geoid, the bands use vertical separation (300 m and 120 m). Ground, MLAT and TIS-B are shown and silent. A position jump above 2 km/s is dropped. Positions older than 60 s are dropped. A replay cursor does not beep.

The map draws at most 40 symbols and the counter keeps the total. One traffic beep is shared by every target, at most every 15 s, and it ranks below link loss: a lost link silences it. The tone is not the link-loss tone.

Traffic is not written to CSV, PDF, GeoJSON or F3. The log does not store the URL or the key.

Tests use fixtures and a simulated receiver. There is no flight with a physical ADS-B receiver, and this display is not a separation service. Look outside and use official traffic services.
