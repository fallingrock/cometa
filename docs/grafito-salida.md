# Autopilot y emisión de prueba en Cometa

**Vigente en Cometa 1.13.4.** Las tres maniobras, su repetición y el recuento de ejemplo funcionan con el escenario incluido, sin dron, conexión a Internet ni modelos instalados. El formulario de emisión de esta página sigue siendo un ensayo sin socket. La publicación real está en [emisión](EMISION.md): solo `rtmp://127.0.0.1`, y no en vuelo.

## Probar el seguimiento en un minuto

1. Sin una sesión de equipo abierta, entra en **F10 → Misión**. Selecciona **Sígueme** y revisa el recorrido previsto. La ortofoto corresponde al escenario de práctica.
2. Pulsa **Preparar simulación**. Ya en el visor, espera a ver la escena y centra los controles. **Iniciar simulación**, Intro o una pulsación nueva de A confirman la maniobra. Puedes cancelar antes de empezar. F8 amplía el visor.
3. Observa al piloto virtual. Prueba **Tomar control**, Espacio, A o mueve los mandos. Para ensayar una interrupción distinta, vuelve a preparar la maniobra y pulsa **Simular pérdida**. La referencia desaparece y el seguimiento queda detenido. Al volver al visor tendrás que iniciar otra maniobra para repetirlo.
4. Abre **Ver qué pasó** o pulsa **F4** al terminar. La repetición empieza en el último instante registrado. Arrastra la línea de tiempo o pulsa **Reproducir** para comparar la trayectoria del dron y la referencia. **Volver al simulador** cierra la revisión.
5. **F9** sale del simulador. La última traza se conserva en memoria hasta iniciar otro ejercicio, reiniciar la escena, salir o confirmar **Borrar repetición** en F4. El borrado afecta solo al ensayo. No se guarda vídeo ni se añade un vuelo al historial real.

![Tres maniobras y trazado sobre el escenario de práctica](img/grafito/guia-mision.webp)

![Sígueme con el piloto virtual y la acción para recuperar el control](img/grafito/guia-visor.webp)

![Repetición local en el instante de perder la referencia](img/grafito/guia-repeticion.webp)

### Qué mide cada ejercicio

| Maniobra | Referencia | Cómo interpretar el resultado |
| --- | --- | --- |
| Sígueme | Piloto virtual que avanza por el camino | El simulador conoce su posición. La distancia indicada es horizontal. El seguimiento no usa reconocimiento de personas. |
| Vigilar | Zona circular alrededor de un punto fijo | Un caminante virtual atraviesa la zona. La cámara mantiene la referencia fija. El cruce está programado y no evalúa un detector real. |
| Buscar | Franjas del rectángulo o polígono elegido | Solo se cuentan los tramos completos. El contador no acredita visibilidad ni detección de objetos. |

Cada ensayo dura como máximo 45 segundos simulados y requiere el perfil asistido en vuelo. Si estás viendo un clip o usando un perfil Whoop, vuelve a la cámara de práctica y selecciona el perfil asistido. La guía se interrumpe si abres el menú, pierdes el foco, cambias de mando o falta una imagen o telemetría válida. Si el reloj retrocede, la práctica se detiene. Para retomarla debes iniciar otro ensayo. [Ver pruebas de interrupción](plans/control-manual.md#interrupción-del-simulador).

### Revisar un cruce y una zona incompleta

En **Vigilar**, observa cómo el caminante entra en el círculo a los cinco segundos. Mientras está dentro, el visor muestra **Cruce simulado**. Al terminar el ensayo, selecciona **Ver cruce** en F4. La reproducción se detiene justo en la entrada. Si interrumpiste antes de ese instante, el botón no aparece.

![El caminante entra en la zona de práctica](img/grafito/guia-vigilar.webp)

![Revisión del cruce en F4 con su hora y el acceso al instante de entrada](img/grafito/guia-cruce.webp)

### Dibujar y ensayar una zona de búsqueda

Abre **F4 → Zona de práctica** sin equipo conectado y sin una repetición guardada. Si ya hay una repetición, entra por **F10 → Misión → Buscar → Ajustar zona**. El mapa representa el claro del simulador. La zona se orienta con el dron virtual y empieza delante de él. El editor mantiene la escala mientras arrastras.

**Rectángulo.** Arrastra el punto blanco o usa los botones de ancho y fondo. El ancho admite de 4 a 9 metros y el fondo de 8 a 20 metros en pasos de 4. Desde Buscar también puedes elegir 6 × 12, 8 × 16 o 9 × 20 metros.

![Misiones en F4 con el editor de práctica y sus controles de tamaño](img/grafito/guia-zona.webp)

**Polígono.** Marca de tres a ocho vértices en orden sobre la cuadrícula de un metro. Para usar el teclado, lleva el foco al mapa con Tab, desplaza el cursor con las flechas y añade cada vértice con Intro. La última arista se cierra sola. Puedes arrastrar un vértice, deshacer la última marca o limpiar el dibujo. Si hay puntos repetidos, lados cruzados o una zona demasiado estrecha, el editor explica qué corregir antes de aplicar.

![Polígono de 117 m² con un entrante que divide dos filas en cuatro tramos](img/grafito/guia-poligono.webp)

**Aplicar** lleva a la vista previa en F10. **Cancelar** descarta la edición. Para iniciar un ensayo hacen falta dos acciones más, **Preparar simulación** e **Iniciar simulación**. Ninguna zona se guarda en el mapa geográfico ni se envía al equipo.

**Cómo leer la repetición.** En el ejemplo hay seis franjas. Las dos inferiores atraviesan la zona de lado a lado. Cada una de las otras dos filas se divide en dos tramos. La línea azul discontinua une los tramos y puede cruzar el entrante. El contorno delimita el barrido previsto y no restringe los desplazamientos del dron virtual. La línea blanca continua muestra dónde estuvo el dron.

Al interrumpir, vuelve a F4 y arrastra el cursor de tiempo. Una marca verde indica una franja terminada. Los círculos huecos y las líneas blancas discontinuas señalan las pendientes. Cada tramo cuenta al alcanzar su extremo tras haber pasado por el inicio. La imagen muestra tres de seis a los 20,5 segundos. El contador mide el recorrido y no acredita que la cámara haya observado toda la superficie.

![Búsqueda interrumpida en F4 con tres franjas terminadas y tres pendientes](img/grafito/guia-busqueda.webp)

**Ajustar zona** en la repetición recupera la forma en F10. El siguiente ensayo usará la posición y orientación actuales del dron virtual. La traza original permanece hasta que inicies otro ejercicio, la borres, reinicies la escena o salgas del simulador.

### Con equipo conectado

F10 separa imagen, posición y visión. **Abrir Visión** lleva a F2. Si falta un modelo, **Tienda de modelos** abre el catálogo de modelos para directo. La descarga requiere una acción del usuario. La vista distingue el análisis en pausa, la carga, los errores y los resultados recientes. Una captura congelada no aporta nuevas observaciones por mucho tiempo que pase. La falta de datos de una fuente no se suple con la posición de otra. Autopilot no envía órdenes al dispositivo. El piloto conserva el control del DJI Neo. Cierra la sesión de equipo antes de preparar una simulación.

## Ensayar una regla de observación

Abre **F10 → Misión → Ejemplo de recuento**. Elige qué contar y cómo tratar los casos dudosos. El sentido del cruce solo afecta al recuento por cruces. **Voz y lenguaje**, **Visión y seguimiento**, **Memoria** y **Límites** completan las 17 preferencias del ejemplo. Cada pestaña conserva su borrador en memoria. **Aplicar cambios** aplica solo la pestaña actual al ejemplo de esta sesión. **Restablecer** recupera los valores iniciales de esa pestaña. Al cerrar Cometa se descartan los ajustes de prueba.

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
| Misión → visor | La preparación requiere una segunda acción con imagen reciente. | Preparar, soltar fuera del botón, confirmar y probar una imagen caducada. |
| Visor → interrupción → F4 | El motivo permanece al volver y la guía queda desactivada. | Ratón, teclado y eventos de mando sintéticos. Cambio de foco, pérdida, retorno y borrado al salir con F9. |
| Vigilar → Ver cruce | La repetición usa el mismo reloj y la misma referencia fija que el visor. | Interrupción anterior al cruce, entrada, salida, salto y pausa en F4. |
| Buscar → F4 | El área elegida se conserva. Las franjas futuras siguen pendientes. | 24 tamaños rectangulares, contornos con entrantes, clic, teclado y arrastre con tres orientaciones, cancelación, edición desde F4 y borrado en dos pasos. |
| Equipo conectado → F2 | Solo observación. | Comprobar la ausencia de acciones de movimiento y de datos ficticios con una sesión sintética. |
| Autopilot → preferencias | La pestaña indica los cambios pendientes y la aplicación a la sesión. Al restablecer se conserva el resto del perfil. | Clic en Aplicar y Restablecer, cinco pestañas y límites del texto en ambos tamaños. |
| Misión o Memoria → revisión | La ficha distingue contado y descartado con texto y contorno. Volver conserva la pestaña y los valores. | Selección de ambas pistas desde los dos orígenes y regreso. |
| Emisión → comprobar | Sin emitir, comprobación local, formato correcto o error con motivo. Revisar datos recupera el formulario. | Rechazo de ruta con clave, usuario, protocolo distinto, puerto imposible y clave vacía. La clave no aparece en los textos dibujados ni queda en el historial de deshacer. |
| Revisión → directo simulado | Se requiere el simulador y una acción posterior a la comprobación. Salir al visor conserva el estado. | Inicio bloqueado fuera de la demo. Se descarta el destino y se mide el tiempo activo sin sumar cortes. |
| Directo → corte → reconexión | Se puede reconectar o pasar a confirmar el fin. Cancelar mantiene el estado anterior. | Clics en interrupción y reconexión, confirmación y regreso. |
| Directo → terminar | El foco de teclado entra en Seguir emitiendo. La confirmación final permite volver a la cabina o configurar otra salida. | Tab, Mayús + Tab, Intro mantenido, pulsación nueva y cierre confirmado. |

También se cotejaron las capturas nativas de **Misión** y **Emisión de cámara** con las referencias del manual de Grafito. Los controles usan los roles de tema, el juego de iconos y las tipografías compartidas. Los catálogos de [preferencias](../crates/cometa/assets/i18n/studio.tsv), [maniobras](../crates/cometa/assets/i18n/guide.tsv) y [repetición](../crates/cometa/assets/i18n/guide_replay.tsv) contienen los textos en siete idiomas.

Para repetir las comprobaciones locales, ejecuta los siguientes comandos desde el repositorio.

```sh
cargo test --locked -p cometa -- stream::tests autopilot::tests lessons:: guide_replay:: autopilot::planner::
cargo test --locked -p cometa --test integration guide_isolation::
cargo test --locked -p cometa-core -- demo_guide:: mavlink::
cargo test --locked -p cometa-core --test integration guide_motion:: -- --nocapture
```

### Cómo se obtuvieron las capturas

La compilación de depuración admite escenas reproducibles con `--demo` y `COMETA_SCREENSHOT`. Las escenas avanzan en pasos de 25 ms. La repetición de Sígueme inyecta una pérdida de referencia a los diez segundos. Vigilar se detiene a los 6,125 segundos y la repetición de Buscar a los 20,5 segundos, ambas con una interrupción manual simulada. El menú, el visor, el minimapa y los controles son los de la aplicación. Estas imágenes no miden el rendimiento en tiempo real.

Para reproducir el recorrido en macOS, usa un perfil temporal y deja que cada ventana se cierre antes de abrir la siguiente.

```sh
cargo build --locked -p cometa
(
  temp_dir=$(mktemp -d)
  export COMETA_HOME="$temp_dir/home" COMETA_MODELS_DIR="$temp_dir/models"
  export COMETA_FLIGHTS="$temp_dir/flights" COMETA_LANG=es COMETA_DEMO_CLOSE=6
  for size in 960x600 1280x800; do
    export COMETA_SIZE="$size"
    COMETA_MENU=autopilot COMETA_SCREENSHOT="$temp_dir/mission-$size.png" target/debug/cometa --demo
    COMETA_MENU=autopilot COMETA_PANEL=ap-area COMETA_SCREENSHOT="$temp_dir/area-$size.png" target/debug/cometa --demo
    COMETA_MENU=replay COMETA_PANEL=practice-map COMETA_SCREENSHOT="$temp_dir/f4-area-$size.png" target/debug/cometa --demo
    COMETA_MENU=autopilot COMETA_PANEL=ap-polygon COMETA_SCREENSHOT="$temp_dir/polygon-$size.png" target/debug/cometa --demo
    for panel in guided-ready guided guided-watch guided-watch-replay guided-search guided-search-replay guided-polygon-replay guided-end guided-replay; do
      COMETA_PANEL="$panel" COMETA_SCREENSHOT="$temp_dir/$panel-$size.png" target/debug/cometa --demo
    done
    COMETA_IMMERSIVE=1 COMETA_PANEL=guided-wide COMETA_SCREENSHOT="$temp_dir/wide-$size.png" target/debug/cometa --demo
  done
  echo "$temp_dir"
)
```

Quedan pendientes la prueba con lector de pantalla, el mando y el tacto físicos, así como una revisión manual de todas las traducciones con ampliación al 200 %. Este recorrido no ejecuta el emisor independiente ni comprueba el transporte RTMP real.
