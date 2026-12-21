# Zonas UAS de ENAIRE

**Cometa 1.13.4.** La capa es una caché local de las zonas geográficas publicadas. Cometa no es el visor oficial de ENAIRE y no autoriza el vuelo. [English](#english).

## Cuatro estados

La evaluación solo usa estos cuatro estados, traducidos en los siete idiomas:

| En la interfaz | Qué significa |
|---|---|
| **Sin comprobar** / Not checked | No hay capa, falta una tesela o no se pudo evaluar. |
| **Revisar** / Review | Hay que mirar la zona antes de decidir. |
| **Zona publicada** / Published zone | El tramo toca una zona de la capa cargada. |
| **Capa incompleta** / Incomplete layer | La capa no basta para evaluar ese tramo. |

Ninguno significa «fuera», «libre» o «seguro». No hay un quinto estado verde. Un horario que no se puede leer se trata como zona activa. La propiedad intelectual de una zona no se pinta en rojo ni bloquea el mapa.

Abre siempre el [visor oficial de ENAIRE](https://drones.enaire.es/) y la normativa vigente. La tarjeta de la zona y la ficha sobre el vídeo (arriba a la derecha, con la imagen en directo) repiten el estado; no sustituyen esa consulta. El texto largo del aviso sale al pasar el cursor.

## Geometría y relieve

Se conserva el anillo original, aparte del anillo simplificado que se pinta. Entran `Polygon`, `MultiPolygon`, colecciones y agujeros. El borde cuenta como dentro. El ZIP se comprueba por tamaño y CRC-32, y el host de la capa es el de ENAIRE.

El relieve opcional es Terrarium (EGM96, no el elipsoide WGS84), de zoom 9 a 12, unos 19 m por píxel en el zoom 12, con una incertidumbre vertical de unos 16 m. Si el recuadro todavía no está en la caché, la interfaz avisa: «El recuadro de terreno sale hacia AWS.» Sin tesela, el estado sigue siendo **Sin comprobar**. El perfil es orientativo.

## Subir una misión

Los cuatro estados piden una confirmación explícita. No hay un atajo. La misma puerta vale en la interfaz y en el driver: sesión MAVLink viva, vehículo desarmado, en STANDBY y en tierra. La subida no arma, no despega y no cambia el modo de vuelo.

Un sello junta los puntos, la capa, el relieve y el datum. Si mueves un punto, el sello deja de valer y hay que volver a evaluar. `MAV_FRAME_GLOBAL_RELATIVE_ALT` no se compara con una altura AMSL sin datum.

## Valla

La valla MAVLink (`mission_type` 1) no entra en la 1.13.4. Este binario no puede escribir ese campo, y no hay una relectura en SITL de ArduPilot y PX4 que la justifique. No uses la evaluación local como si el vehículo hubiera recibido una geocerca.

Los polígonos de ENAIRE no se exportan al GeoJSON ni al informe.

## English

The layer is a local cache of published geographical zones. Cometa is not the official ENAIRE viewer and does not clear a flight. Open [drones.enaire.es](https://drones.enaire.es/) and the current rules.

Assessment has four states, in all seven interface languages: **Not checked**, **Review**, **Published zone** and **Incomplete layer**. None of them means clear, outside or safe. There is no green fifth state. An unreadable schedule is treated as active. A cabin chip repeats the state.

The original ring is stored separately from the simplified ring used for drawing. Polygons, multipolygons, collections and holes are kept. The border counts as inside. The ZIP is checked for size and CRC-32.

Optional terrain is Mapzen Terrarium on EGM96, zoom 9–12, about 19 m per pixel at zoom 12, with about 16 m of vertical uncertainty. If the box is not cached, the interface says the terrain box is sent to AWS. A missing tile stays **Not checked**. The profile is indicative.

All four states require an explicit confirmation before a mission upload. The same gate applies in the UI and the driver: a live MAVLink session, disarmed, STANDBY, and on the ground. The upload does not arm, take off or change the flight mode. A seal covers the points, the layer, the terrain and the datum. Moving a point breaks the seal. Relative-altitude frames are not compared with AMSL without a datum.

The MAVLink geofence (`mission_type` 1) is out of 1.13.4. This build cannot encode that field, and there is no ArduPilot/PX4 SITL read-back to justify a partial upload. Do not treat the local assessment as a fence on the vehicle. ENAIRE polygons are not written to GeoJSON or the flight report.
