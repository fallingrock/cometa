# Pruebas de integración sin dron

## Alcance

**F1 → Betaflight** abre el banco USB de solo lectura. **F1 → MAVLink** ofrece telemetría y misiones por UDP en fase experimental. Ninguno de estos dos paneles habilita el pilotaje manual.

El vehículo simulado de las pruebas de MAVLink intercambia mensajes por UDP local. Las pruebas verifican la telemetría, las respuestas a órdenes, la transferencia de misiones en tierra y el cierre de sesión. En modo SEGURO el simulador debe recibir mensajes de presencia sin recibir ejes de mando ni peticiones de armado. Una prueba independiente comprueba que las peticiones de armado del controlador respeten las comprobaciones del autopiloto.

En Cometa 1.13.4, el primer mensaje de presencia válido de un vehículo fija dirección IP, puerto, sistema y componente para esa sesión UDP. El componente 68 de DroneBridge no cuenta como vehículo. Los mensajes salientes pasan por una lista blanca. Sin entrada fiable la sesión vuelve a SEGURO. La valla (`mission_type` 1) no se codifica. Las pruebas mezclan emisores locales, telemetría y respuestas ajenas, simulan una pérdida y comprueban el cierre durante una transferencia. Tras perder la baliza se descartan las muestras y las operaciones pendientes. La sesión mantiene la identidad elegida y vuelve a modo seguro. En `udpout` se usa una baliza de la estación para anunciar el puerto local al destino configurado.

Este filtro no autentica al emisor. Una respuesta clásica sin identificador de transacción puede ser ambigua si se repite la misma operación. Una transferencia aceptada tampoco demuestra que el vehículo haya ejecutado la misión.

Estas pruebas no validan ArduPilot SITL, PX4 ni un autopiloto físico. El banco de CRSF se ejecuta en macOS, Linux y Windows. Consulta los [drivers y límites de cada conexión](DRIVERS.md).

## Ejecución local

```
cargo test -p cometa-core mavlink
cargo test -p cometa-core betaflight
cargo test -p cometa-core --test integration crsf_sim::
```

Para el banco de failsafes del motor del DJI Neo (sin dron, sin Wi-Fi, sin ventana; no tiene relación con MAVLink):

```
cometa --firefight
```

Corre 5 casos (enlace, batería, mando, vídeo, geocerca) contra el motor real y sale con código 0 si todos pasan, 1 si alguno falla.
