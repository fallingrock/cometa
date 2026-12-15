# Autopilot y emisión de prueba en Cometa

Los dos recorridos son **simulaciones locales**. El DJI Neo sigue bajo control manual. Ninguna de estas pantallas envía órdenes al dron, habilita un micrófono, abre una cámara, ejecuta modelos ni publica vídeo.

## Ensayar una regla de observación

Abre **Autopilot** con F10. En **Misión** elige qué contar y cómo tratar los casos dudosos. El sentido del cruce solo afecta al recuento por cruces. **Voz y lenguaje**, **Visión y seguimiento**, **Memoria** y **Límites** completan las 17 preferencias del ejemplo. Cada pestaña conserva su borrador en memoria. **Aplicar cambios** aplica solo la pestaña actual al ejemplo de esta sesión. **Restablecer** recupera los valores iniciales de esa pestaña. Al cerrar Cometa se descartan los ajustes de prueba.

Desde Misión o Memoria abre **Revisar el cruce de ejemplo**. Alterna entre el coche 20 y la furgoneta 07 y vuelve a la pestaña de origen. El recuento de la toma 339 es fijo, con cuatro vehículos contados y un descarte en el fotograma 57. Un esquema dibujado en la app sustituye las fotografías de evaluación, cuyo permiso de redistribución no está confirmado. El esquema conserva las pistas y la regla de la prueba.

![Misión de ejemplo con un esquema del cruce y la regla de recuento](img/grafito/autopilot.webp)

## Ensayar la salida de cámara

1. Abre **Ajustes → Emisión** o usa **Mayús + E** desde la cabina. Con el simulador activo verás su imagen disponible. La alternativa identificada como **Imagen de ejemplo** es una ilustración sintética del embalse procedente de la entrega de Grafito, incluida en [Embalse.jpg](../crates/cometa/assets/grafito/Embalse.jpg).
2. Usa el ejemplo o un servidor ficticio como `rtmps://directo.example/live`. Solo se admiten nombres de prueba en `.example`, puerto opcional y un segmento de ruta. Introduce una clave ficticia separada. RTMPS es la opción inicial. RTMP muestra una advertencia de canal sin cifrar.
3. Alterna la salida limpia y la salida con indicadores. Elige resolución y tasa. **Probar conexión** comprueba localmente el formato. Una prueba correcta permite revisar el perfil. No acredita que ningún servidor acepte esa señal. **Simular fallo** permite ensayar la corrección sin perder los valores.
4. Activa el simulador con F9 antes de iniciar la prueba de directo. La cabina y el visor identifican la simulación separada de REC. El tiempo mide el ensayo y el contador registra los cortes que simulas. No se inventan mediciones de red. Prueba **Simular corte** y después **Reconectar** o **Finalizar**.
5. **Detener emisión** requiere confirmación. Cancelarla conserva el estado anterior. Terminar deja intacta la grabación. Salir del panel borra el destino y la clave de la interfaz. Si el ensayo ya empezó, se conserva hasta que termine o salgas del simulador.

La clave está siempre enmascarada y se descarta al iniciar la simulación. El formulario no guarda el historial de deshacer de esos campos. No introduzcas credenciales reales. El programa independiente de emisión del paquete de diseño es una herramienta aparte. Si sigue una grabación HEVC necesita que REC continúe escribiendo el archivo.

![Ajustes de emisión con el destino de ejemplo, la señal, la resolución y la tasa](img/grafito/emision.webp)

## Revisión de los recorridos

La comprobación automática usa los controles nativos de egui con datos ficticios. El área de trabajo mide 998 × 628 puntos en la ventana de 1280 × 800 y 732 × 476 en la de 960 × 600. En el diseño compacto se reducen las separaciones y los márgenes interiores. Los controles conservan un objetivo mínimo de 44 puntos y la vista admite desplazamiento vertical si crece el contenido.

| Recorrido | Estado y vuelta | Comprobación |
|---|---|---|
| Autopilot → preferencias | La pestaña indica los cambios pendientes y la aplicación a la sesión. Al restablecer se conserva el resto del perfil. | Clic en Aplicar y Restablecer, cinco pestañas y límites del texto en ambos tamaños. |
| Misión o Memoria → revisión | La ficha distingue contado y descartado con texto y contorno. Volver conserva la pestaña y los valores. | Selección de ambas pistas desde los dos orígenes y regreso. |
| Emisión → comprobar | Sin emitir, comprobación local, formato correcto o error con motivo. Revisar datos recupera el formulario. | Rechazo de ruta con clave, usuario, protocolo distinto, puerto imposible y clave vacía. La clave no aparece en los textos dibujados ni queda en el historial de deshacer. |
| Revisión → directo simulado | Se requiere el simulador y una acción posterior a la comprobación. Salir al visor conserva el estado. | Inicio bloqueado fuera de la demo. Se descarta el destino y se mide el tiempo activo sin sumar cortes. |
| Directo → corte → reconexión | Se puede reconectar o pasar a confirmar el fin. Cancelar mantiene el estado anterior. | Clics en interrupción y reconexión, confirmación y regreso. |
| Directo → terminar | El foco de teclado entra en Seguir emitiendo. La confirmación final permite volver a la cabina o configurar otra salida. | Tab, Mayús + Tab, Intro mantenido, pulsación nueva y cierre confirmado. |

También se cotejaron las capturas nativas de **Misión** y **Emisión de cámara** con las referencias del manual de Grafito. Los controles usan los roles de tema, el juego de iconos y las tipografías compartidas. [El catálogo](../crates/cometa/assets/i18n/studio.tsv) contiene los textos de ambos recorridos en siete idiomas.

Este comando repite las comprobaciones locales de ambos paneles.

```sh
cargo test --locked -p cometa -- stream::tests autopilot::tests
```

Quedan pendientes la prueba con lector de pantalla, el mando y el tacto físicos, así como una revisión manual de todas las traducciones con ampliación al 200 %. Este recorrido no ejecuta el emisor independiente ni comprueba el transporte RTMP real.
