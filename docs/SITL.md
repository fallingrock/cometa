# Pruebas de integración sin dron

[Drivers](DRIVERS.md) · [Primer vuelo](primer-vuelo.md)

## Alcance

El vehículo simulado de las pruebas de MAVLink intercambia mensajes por UDP local. Comprueban la telemetría, las respuestas a órdenes, la transferencia de misiones en tierra y el cierre de sesión. Con el seguro puesto, el simulador recibe mensajes de presencia y peticiones de telemetría, pero ni ejes de mando ni peticiones de armado. Otra prueba comprueba que las peticiones de armado respetan las comprobaciones del autopiloto.

El primer mensaje de presencia válido fija dirección IP, puerto, sistema y componente para esa sesión. El componente 68 de DroneBridge no cuenta como vehículo. Los mensajes salientes pasan por una lista blanca. La geocerca no se sube. Las pruebas mezclan emisores locales y respuestas ajenas, simulan una pérdida y comprueban el cierre durante una transferencia. Tras perder la presencia se descartan las muestras y las operaciones pendientes, salvo aterrizar y desarmar, y la sesión vuelve al seguro. Con `udpout`, la estación anuncia su puerto local al destino.

Este filtro no autentica al emisor. Una respuesta sin identificador de transacción puede ser ambigua si se repite la misma operación. Una transferencia aceptada no demuestra que el vehículo haya ejecutado la misión.

Nada de esto valida ArduPilot SITL, PX4 ni un autopiloto físico. Las pruebas de CRSF usan un módulo simulado y las del banco USB, una placa simulada y capturas.

## Ejecución local

```
cargo test -p cometa-core mavlink
cargo test -p cometa-core betaflight
cargo test -p cometa-core --test integration crsf_sim::
```

Los failsafes del motor del DJI Neo tienen su propio banco (`cometa --firefight`), explicado en [primer-vuelo.md](primer-vuelo.md#comprobar-los-failsafes-sin-dron).

Para probar la conexión a mano con un simulador SITL: **Conexión › MAVLink › Simulador SITL** (`udpin:0.0.0.0:14550`).
