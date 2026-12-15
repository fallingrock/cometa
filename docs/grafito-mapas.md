# Grafito · Mapas y revisión de misiones

## Investigar un instante del vuelo

En **Misiones → Historial → Abrir CSV** selecciona el [recorrido de ejemplo](examples/oaks.csv). La biblioteca conserva el archivo seleccionado junto a su vista previa. La miniatura encuadra la ruta sin cambiar la posición ni el zoom del mapa de trabajo.

1. Al abrir el CSV aparece **Gráficas**. Desde la ficha del historial también puedes pulsar **Ver gráficas**. Las tres curvas comparten un reloj. Pulsa **G** para enfocar una serie. Las flechas izquierda y derecha cambian un segundo, o diez con Mayús.
2. **Ver tabla** sitúa la fila más cercana en el centro. Al tocar otra muestra cambia el instante compartido. **Volver a gráficas** conserva el cursor.
3. En **Reproductor** prueba **Ir a** con `03:14.000`. En el ejemplo se ven 26,8 m de altitud, 74 % de batería y 74 ms desde la lectura. Si falta vídeo se muestra la posición sobre el mapa. Si además faltan posiciones se mantienen las curvas disponibles.
4. Con la barra de tiempo enfocada, pulsa **Espacio** para reproducir o pausar, las flechas para buscar e **Intro** para volver a las gráficas. Una interrupción deja una discontinuidad. Las muestras caducadas no añaden distancia al recorrido.
5. Pulsa la imagen del recorrido para abrir **Mapa**. El círculo y su hora pertenecen a la reproducción. El dron, el piloto y el origen en vivo tienen marcas independientes.

## Ampliar y desplazar el mapa

Abre **Misiones → Mapa** o entra en **Pantalla completa**. La miniatura del historial y la del reproductor sirven para abrir el mapa de trabajo.

| Dispositivo | Acercar y alejar | Desplazar |
|---|---|---|
| Trackpad de Mac | Coloca el puntero sobre el lugar que quieres conservar a la vista. Separa dos dedos para acercarte y júntalos para alejarte. | Desliza dos dedos en la misma dirección. |
| Pantalla táctil | Inicia la pinza con ambos dedos sobre el terreno. El punto entre los dedos sigue su movimiento mientras cambia la escala. | Arrastra con un dedo o mueve ambos juntos. |
| Ratón | Gira la rueda sobre el lugar que quieres ampliar. | Arrastra con el botón izquierdo. |
| Teclado | Con el mapa enfocado, pulsa **+** o **−**. | Usa las flechas. Mantén **Mayús** para ajustar con pasos más pequeños. |

En **Comparar**, arrastra el separador con un dedo para moverlo. Con dos dedos puedes ampliar las dos capas a la vez sin mover el separador. En **Planificar**, levanta ambos dedos al terminar la pinza. Para añadir un punto, da después un toque independiente con la opción de añadir puntos activa. Empieza el gesto fuera de los botones y las barras flotantes.

## Comparar el terreno y preparar un plan

En **Mapa** puedes cambiar de cartografía sin salir de la vista. España, Canarias y Mundo cambian el encuadre. El cálculo de una descarga y la obtención de cartografía externa requieren conexión. Para revisar una zona local abre **Pantalla completa → Explorar → El Encinar · Simulador**. Si no ves el panel, pulsa la pestaña activa o la flecha lateral.

- **Estudio**. Pulsa **Esc** para volver al lugar de entrada.
- **Comparar**. Elige A y B en el propio mapa. Arrastra la separación, o enfócala y usa las flechas para moverla un punto porcentual. Con Mayús avanza diez puntos. Intro la centra. Cada capa identifica su procedencia y señala si falta cobertura.
- **Planificar**. Selecciona un punto existente en la lista o en el mapa. Con la opción de añadir puntos activa, pulsa en un lugar libre o usa Intro sobre el centro del lienzo. La tabla distingue la distancia acumulada y la cota del terreno. La altura sobre el origen es un valor distinto. El perfil inferior identifica el punto seleccionado. Sustituir puntos por una rejilla, limpiar una ruta o descartar cambios requiere confirmación cuando hay datos en riesgo. **Guardar copia** crea otro plan.
- **Bosque**. El interruptor de encinas y pinos muestra el inventario del simulador. El análisis ExG trabaja con ortofotos descargadas y mide celdas según el color. No proporciona un recuento de árboles.
- **Minimapa**. En la simulación se utiliza la ortofoto local del terreno. El visor real usa la posición recibida, la cartografía local disponible y, si pierde el enlace, la última posición conocida con su antigüedad.

Las imágenes del ejemplo proceden de los mosaicos PNOA del simulador a niveles de zoom 19 y 17. El relieve utiliza su MDT05 suavizado. Las curvas de nivel se trazan cada 2 m por interpolación sobre la cuadrícula de 5 m. Al ampliar la vista conservan el grosor. Ambos proceden del IGN/CNIG, CC BY 4.0, scne.es. El perfil del simulador es ilustrativo. No determina el origen, los avisos de despeje ni la elevación exportada. El cálculo operativo sigue necesitando el paquete de elevación local y una referencia válida. Los archivos GPX y KML se mantienen en dos dimensiones si falta la cota del origen.

## Revisión local

Las pruebas de `map_studio::gestures` inyectan eventos de egui en el mapa de Misiones y en el Estudio. Comprueban el anclaje del zoom, la inercia del trackpad, los límites del mapa y el desplazamiento del panel. También simulan ambos órdenes de retirada de los dedos para detectar pulsaciones involuntarias en el planificador y prueban la pinza sobre el separador y los controles flotantes.

| Recorrido | Estado, recuperación y evidencia |
|---|---|
| Historial → sesión · `history` | Inicio vacío con apertura de CSV y preparación de mapas, carga, selección, búsqueda y actualización. Las pruebas cubren cambios de archivo, sustitución y vuelta a la misma hora. |
| Mapa → Estudio → Mapa · `map`, `map-full` | El mapa y el estudio comparten centro y escala. En vistas pequeñas el selector se sitúa encima de las coordenadas. Las pruebas verifican proyección, crédito, posición de etiquetas y límites de memoria. |
| Comparar → capas · `map-compare` | Se usa el relieve del ejemplo o las hojas disponibles. Los ensayos de teclado comprueban que solo la superficie enfocada recibe las flechas, además del límite del 5 al 95 %. |
| Plan → puntos y perfil · `map-plan` | Lista virtual de puntos, avisos de falta de relieve y confirmación de sustitución. Las pruebas comprueban que el perfil de ejemplo nunca habilita datos de exportación y que se rechaza una ruta que sale de su cobertura. |
| Bosque → inventario · `map-forest` | Recuento visible con procedencia de ejemplo y acceso independiente al análisis de una ortofoto descargada. La prueba local no solicita imágenes a proveedores. |
| Reproductor → cronología y exportación · `player`, `timeline` | Se conserva la distinción entre pista limpia, HUD, datos del fotograma y datos de la misión. Los ensayos usan datos locales y cubren tiempos con huecos, cambios de pista y grabaciones incompletas. |
| Gráficas → tabla → reproductor · `charts`, `samples` | Tabla de 273 muestras con foco, desplazamiento y posición sincronizada. Las pruebas verifican los pasos exactos de reloj, límites y discontinuidades. |
| Cabina → minimapa · `cabina` | El nombre de la demo permanece en la cabina. Se comprueba que la etiqueta de distancia deja libres los marcadores y el aviso de pérdida de enlace. |

Para repetir la selección de pruebas en una copia de trabajo aislada ejecuta

```sh
cargo test --locked -p cometa --bin cometa -- map_studio:: minimap:: missions_ui:: player:: atlas_ui:: exact_clock_keeps_keyboard_and_touch_edits_inside_missions
```

Los identificadores de la tabla corresponden a los paneles de la revisión visual. Esta utiliza capturas de la aplicación compilada en macOS a 1280 × 800 y 960 × 600, con el recorrido incluido y una selección de ocho de sus puntos para el plan de prueba. Las diferencias respecto a las láminas reflejan los archivos disponibles, el instante seleccionado y la disponibilidad de datos. Se conservan las acciones de importar, exportar, analizar y actualizar.

Los controles de mapa y transporte reservan 44 unidades lógicas para la interacción principal. Se ha revisado también el mapa en alemán a 960 × 600. La revisión de teclado se concentra en el lienzo, el separador, las curvas y el reloj. Queda por completar una auditoría de todos los recorridos con foco y contraste medido sobre vídeo.

La comprobación no incluye un dron, receptor, mando o pantalla táctil físicos, una descarga externa, una sesión en Windows o lector de pantalla. Quedan fuera las pruebas de archivos externos y duración prolongada marcadas como opcionales por el proyecto. El alcance de estos recorridos tampoco requiere emitir vídeo.
