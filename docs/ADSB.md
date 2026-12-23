# Tráfico ADS-B

[English](#english)

El tráfico aéreo muestra los aviones que emiten ADS-B cerca de ti. Está apagado hasta que lo actives. Es información: no sustituye a mirar, no es un servicio de separación ni una autorización de vuelo.

## Activarlo

En **Ajustes › Espacio aéreo**, sección **Otros aviones**:

1. Activa **Mostrar otros aviones**.
2. Si tienes un receptor tipo readsb en tu red, escribe en **Dirección de tu receptor** la de su `aircraft.json`, por ejemplo `http://192.168.1.4/data/aircraft.json`. Solo se admite `http` hacia este equipo o tu red local, sin usuario ni claves en la dirección.
3. Sin receptor, puedes activar **Sin receptor, usar la nube de adsb.lol** y pegar tu **Clave de la nube**. Necesita saber dónde vuelas y envía ese punto redondeado a 1 km: **Tu posición** (en la misma pantalla) o, si no es exacta, el despegue. La clave se guarda en el archivo `traffic.key`, fuera de los ajustes; **Borrar la clave** la quita. Solo se admite `https://api.adsb.lol`; otros servicios (OpenSky, adsb.fi, airplanes.live) se rechazan. Lee antes las condiciones y la licencia ODbL del proveedor.

Debajo del interruptor se lee el estado: **Sin receptor: escribe su dirección o usa la nube**, **Esperando al receptor**, **El receptor no responde**, **El receptor ha dejado de enviar**, **Falta la clave de la nube**, **Falta una posición: elige cómo obtenerla arriba**, **Esa dirección no se admite**, **Recibe aviones, pero no avisa: falta la posición del dron** o cuántos aviones se reciben. En el simulador los aviones son simulados y no se usa la red.

## Cómo se lee

Los aviones salen en los mapas (capa **Tráfico aéreo**) y en el minimapa de la cabina, 40 como máximo; el contador da el total.

Las distancias se miden desde el dron. Si no se sabe dónde está, desde el despegue o desde tu receptor GNSS. Con solo una posición por internet, que puede fallar varios kilómetros, los aviones salen en el mapa pero Cometa no avisa.

Cometa no conoce la presión local ni la ondulación del geoide, así que normalmente no puede comparar la altura del avión con la tuya: dice **altura desconocida** y avisa solo por distancia horizontal (a 500 m y a 1500 m). Calla los que están claramente lejos en vertical: más de 1000 m por encima o por debajo si conoce tu altura, o por encima de 5500 m si no. Espera avisos de más: un avión que pase varios miles de metros arriba también puede pitar.

Los aviones en tierra y los de origen MLAT o TIS-B se muestran sin pitar. Se descartan las posiciones de más de 60 s y los saltos imposibles. Si no llegan datos nuevos en 20 s, desaparecen del mapa.

## El pitido

Suena como mucho uno cada 15 s para todos los aviones, con un tono distinto al de enlace perdido. Si has perdido el enlace con el dron, el tráfico no suena. Sigue el interruptor y el volumen de los avisos.

## Qué no guarda

El tráfico no se escribe en los vuelos, los informes ni el registro, y el registro no guarda la dirección ni la clave.

## Qué falta por probar

Solo se ha probado con datos de ejemplo y receptores simulados. No hay ningún vuelo con un receptor ADS-B real. Mira fuera y usa los servicios oficiales de tráfico.

## English

Air traffic shows the aircraft near you that broadcast ADS-B. It is off until you turn it on. It is information: it does not replace looking, it is not a separation service and it does not clear a flight.

## Turn it on

In **Settings › Airspace**, section **Other aircraft**:

1. Turn on **Show other aircraft**.
2. If you have a readsb-style receiver on your network, type the address of its `aircraft.json` in **Address of your receiver**, for example `http://192.168.1.4/data/aircraft.json`. Only `http` to this computer or your local network is accepted, with no user or keys in the address.
3. Without a receiver, you can turn on **Without a receiver, use the adsb.lol cloud** and paste your **Cloud key**. It needs to know where you fly and sends that point rounded to 1 km: **Your position** (on the same screen) or, if it is not exact, the take-off point. The key is kept in the `traffic.key` file, outside the settings; **Delete the key** removes it. Only `https://api.adsb.lol` is accepted; other services (OpenSky, adsb.fi, airplanes.live) are refused. Read the provider’s terms and ODbL licence first.

The status is shown under the switch: **No receiver: enter its address or use the cloud**, **Waiting for the receiver**, **The receiver is not answering**, **The receiver stopped sending**, **The cloud key is missing**, **That address is not allowed**, **It receives aircraft but gives no warnings: the drone’s position is missing** or how many aircraft are received. In the simulator the aircraft are simulated and the network is not used.

## Reading it

Aircraft show on the maps (**Air traffic** layer) and on the cockpit minimap, 40 at most; the counter gives the total.

Distances are measured from the drone. If its position is unknown, from the take-off point or your GNSS receiver. With only an internet position, which can be kilometres off, aircraft show on the map but Cometa does not warn.

Cometa does not know the local pressure or the geoid undulation, so it usually cannot compare the aircraft’s height with yours: it says **height unknown** and warns by horizontal distance only (at 500 m and 1500 m). It stays silent for those clearly far away vertically: more than 1000 m above or below if it knows your height, or above 5500 m otherwise. Expect extra warnings: an aircraft a few thousand metres up may also beep.

Aircraft on the ground and MLAT or TIS-B ones are shown without beeping. Positions older than 60 s and impossible jumps are dropped. With no new data for 20 s, they leave the map.

## The beep

At most one every 15 s for all aircraft, with a different tone from the lost-link one. If you have lost the link to the drone, traffic stays silent. It follows the alert sound switch and volume.

## What is not saved

Traffic is not written to flights, reports or the log, and the log stores neither the address nor the key.

## What is untested

It has only been tested with example data and simulated receivers. There is no flight with a real ADS-B receiver. Look outside and use official traffic services.
