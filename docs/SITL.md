# Pruebas de integración sin dron

## Alcance

**F1 → Betaflight** abre el banco USB de solo lectura. **F1 → MAVLink** ofrece telemetría y misiones por UDP en fase experimental. Ninguno de estos dos paneles habilita el pilotaje manual.

El vehículo simulado de las pruebas de MAVLink intercambia mensajes por UDP local. Las pruebas verifican la telemetría, las respuestas a órdenes, la transferencia de misiones en tierra y el cierre de sesión. En modo SEGURO el simulador debe recibir mensajes de presencia sin recibir ejes de mando ni peticiones de armado. Una prueba independiente comprueba que las peticiones de armado del controlador respeten las comprobaciones del autopiloto.

Estas pruebas no validan ArduPilot SITL, PX4 ni un autopiloto físico. El banco de CRSF se ejecuta en macOS y Linux. Consulta los [drivers y límites de cada conexión](DRIVERS.md).

## Ejecución local

```
cargo test -p cometa-core mavlink
cargo test -p cometa-core betaflight
cargo test -p cometa-core --test crsf_sim    # solo macOS/Linux
```

Para el banco de failsafes del motor del DJI Neo (sin dron, sin Wi-Fi, sin ventana; no tiene relación con MAVLink):

```
cometa --firefight
```

Corre 5 casos (enlace, batería, mando, vídeo, geocerca) contra el motor real y sale con código 0 si todos pasan, 1 si alguno falla.
