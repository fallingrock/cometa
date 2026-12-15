# Control manual y avisos · resultados locales

**Estado del incidente comunicado** · Abierto. Se reprodujeron fallos que pueden explicar parte de los síntomas. La captura no identifica el modelo, la compilación, la plataforma, la causa del sonido ni el primer punto de divergencia. Los ensayos se hicieron con eventos de interfaz, un receptor UDP en la misma máquina y audio de prueba. No se conectó ninguna aeronave.

[Volver al plan](README.md#p0-control-manual-por-teclado) · [Registro en el manual](../uso.md#registro-f3)

## Qué cambió

| Caso | Antes o fallo inducido | Resultado exigido en la prueba |
| --- | --- | --- |
| Derecha, soltar, foco en botón y derecha de nuevo | La segunda pulsación devolvía 0. | El eje de la interfaz sigue la secuencia 1 → 0 → 1. El foco de edición de texto sí inhibe el control. |
| Salir del menú con la dirección mantenida | La dirección volvía a 1 sin una nueva pulsación. | 1 → 0 → 0 hasta soltar y volver a pulsar. Se cubren también mapa, foco, edición, cambio de mando y pérdida de autoridad. |
| Entrada del teclado caducada o cambio de fuente | Podía continuar una intención anterior. | Al caducar la muestra de teclado a los 250 ms se invalida la dirección anterior. Dos direcciones opuestas no cuentan como soltar todas las teclas. |
| Vídeo entrante mientras se detiene el progreso del envío | Se fuerza la saturación de la cola del emisor local. | Llegan seis paquetes de vídeo sintético. De siete intentos de control, seis salen y uno se descarta. El indicador registra la cola llena. Recuperar el progreso no reactiva la dirección mantenida. |
| Indicador de mandos tras un error | El pie trataba la última muestra como un envío válido incluso al rechazarla. | El pie y el visor comparten el motivo. Durante un fallo o una muestra vencida se dejan de dibujar ejes antiguos. Abrir F3 conserva tanto el motivo como el contexto del menú. |
| Retransmisión pendiente | Una muestra de control anterior podía repetirse después de soltar. | El receptor local recibe una muestra neutra en el reintento. Los reintentos de órdenes discretas, incluido aterrizaje, conservan su contenido. |
| Datos de otra sesión o progreso antiguo | Un paquete ajeno podía renovar la antigüedad del enlace. | Se ignora sin modificar el reloj de recepción. Se prueban la primera secuencia, el desbordamiento del contador y las colas mixtas. |
| Calidad oscilante y pitidos | El vídeo podía degradar el indicador combinado de enlace. | Se registran motivos distintos para vídeo, enlace degradado y falta de respuesta. Las oscilaciones breves no reinician el sonido de forma continua. La pérdida de respuesta tiene prioridad. |

La prueba de transporte comprueba los datagramas en el receptor de ensayo. Sigue pendiente determinar cómo trata cada firmware las retransmisiones con la misma secuencia. Ni el progreso del transporte ni un envío local demuestran ejecución física.

## Cómo interpretar F3

**Control y avisos** reúne hasta 128 cambios de control y 64 solicitudes de audio. Los tiempos se miden desde el inicio de la aplicación. La cabina y F8 muestran las interrupciones detectadas. Copiar o guardar el resumen permite comparar los dos grupos de eventos por su tiempo relativo.

- La entrada recoge la fuente, el foco, el bloqueo y si hay actividad en la interfaz y en el motor. Un cambio de ventana, menú o fuente puede obligar a soltar las teclas.
- El envío registra intentos, envíos aceptados por el sistema, descartes, errores y reintentos neutros. La antigüedad de la telemetría y la del último fotograma se registran por separado. La ejecución permanece como `execution=unknown`.
- El audio indica el motivo y el resultado de la solicitud, incluido si se silenció o falló. Una solicitud entregada al sistema no demuestra que sonara por los altavoces.
- Las nuevas trazas omiten pulsaciones concretas, texto libre, identificadores y coordenadas. **Limpiar** elimina el historial de la vista. Los archivos ya exportados se conservan.

## Repetir las comprobaciones sin equipos

Desde la raíz del proyecto, con las dependencias de desarrollo instaladas, ejecuta los siguientes grupos.

```sh
cargo test --locked -p cometa --bin cometa -- app::interaction::controls:: app::alerts::
cargo test --locked -p cometa-core --lib -- p0_ swudp::tests::
cargo test --locked -p cometa-core --lib -- encounters:: frozen_capture
cargo test --locked -p cometa --bin cometa -- lessons:: guide_replay:: hiker_uses
cargo test --locked -p cometa-core --lib -- demo_guide::
```

[Regresiones de interfaz](../../crates/cometa/src/app/interaction/controls.rs) · [Audio](../../crates/cometa/src/app/alerts.rs) · [Motor](../../crates/core/src/drivers/neo.rs) · [Transporte](../../crates/core/src/swudp.rs)

## Interrupción del simulador

La prueba de interfaz entregó 300 pulsaciones sintéticas de Espacio a egui, 100 por maniobra. En las 300, la guía se detuvo durante el mismo ciclo de entrada y siguió detenida al avanzar el simulador. Se comprobó que no existía sesión de control de hardware.

En una ejecución de depuración aislada en macOS, el tiempo desde la entrega del evento hasta la comprobación de parada fue de 0,026 ms en el percentil 50, 0,029 ms en el 95 y 0,039 ms en el 99. El máximo fue 0,154 ms. Faltan la cola del sistema operativo, la presentación del fotograma, las pruebas bajo carga sostenida y cualquier tramo de radio. Esta medición solo cubre la función local.

```sh
cargo test --locked -p cometa --bin cometa repeated_space_takeovers -- --nocapture
```

## Límites de la revisión

Se comprobó la aplicación compilada en macOS Apple Silicon, en una carpeta de prueba con firma local. Para Windows se comprobó la compilación de los módulos de audio, transporte SWUDP, encuentros y calidad del enlace para x86-64 MSVC. La compilación completa quedó bloqueada por la falta del SDK de Windows. Faltan la ejecución en Windows y Legion Go, la validación con los periféricos de destino y la comparación con el diagnóstico original si está disponible. Conservar el bloqueo de publicación de este recorrido hasta revisar esa evidencia. No pedir al piloto que repita el incidente en vuelo.
