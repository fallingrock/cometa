# Autopilot

[English](#english)

**Autopilot** son cuatro ejercicios en el simulador. Ninguno mueve un dron real: con un equipo conectado, solo observa. No necesitas dron, Internet ni modelos. Ábrelo desde la barra lateral o con **F10**.

![Autopilot con Sígueme elegido y el recorrido previsto sobre la foto del claro](img/app/autopilot-es.webp)

## Qué hace cada ejercicio

| Ejercicio | Qué pasa | Dura |
|---|---|---|
| **Sígueme** | El dron sigue a un piloto virtual que camina por el claro. Conoce su posición: no reconoce personas | 45 s |
| **Vigilar** | El dron se queda quieto mirando un punto y un excursionista lo cruza a los 5 s. El cruce está programado: no prueba ningún detector | 45 s |
| **Buscar** | El dron recorre una zona en pasadas separadas 4 m. Se miden las pasadas, no lo que ve la cámara | hasta 45 s |
| **Practicar a mano** | Vuelas tú: quédate en el sitio, avanza 4 m al norte y vuelve, manteniendo cada posición 3 segundos | 60 s |

## Preparar y empezar

1. Elige el ejercicio. El mapa enseña lo que se va a volar.
2. Pulsa **Preparar simulación**. Si no había simulador abierto, se abre.
3. En la cabina, deja teclas y palancas en reposo y pulsa **Iniciar simulación** (o **Intro**, o **A** en el mando). Con **Cancelar** no empieza.

Hace falta volar en el simulador con el perfil asistido y con su cámara. Si no, Autopilot lo dice y ofrece el botón que lo arregla: **Usar el perfil asistido**, **Volver a la cámara del simulador** o **Empezar de nuevo en el aire**.

Al terminar un ejercicio, el dron y el piloto virtual se quedan donde estaban y el siguiente empieza desde ahí. Si desde ese punto la maniobra no puede llegar al final, el botón principal pasa a ser **Volver al claro**.

**Practicar a mano** empieza directamente con **Empezar a practicar** y vale cualquier perfil. La cabina te dice hacia dónde moverte. Puntúa hasta 100 y resta 5 por cada vez que te sales de una posición o chocas. **Última vez** guarda la nota mientras Cometa está abierto.

## Interrumpir

- **Tomar el mando**, **Espacio** o cualquier orden de las palancas devuelven el control.
- **Perder la referencia** ensaya qué pasa si el dron deja de ver a quién sigue.
- Abrir el menú o la Pausa, o que la ventana pierda el foco, detiene la maniobra.

Una maniobra detenida no se reanuda: prepara otra. **F9** sale del simulador.

## Repasar

Al terminar, pulsa **Repasar** en la cabina o **Repasar la última maniobra** en Autopilot. **F4** hace lo mismo al acabar y, durante la maniobra, la detiene y abre el repaso. Verás el recorrido sobre el mapa, las cifras (distancia al piloto, cuánto se movió o pasadas completas) y una lista de momentos, como **Cruce simulado**: tócalo para ir a ese instante. La barra inferior reproduce la maniobra. **Repetir la maniobra** prepara otra igual y, en Buscar, **Ajustar la zona** recupera la forma.

El recorrido se guarda solo en memoria. Se pierde al hacer otro ejercicio, borrarlo con **Borrar el recorrido**, reiniciar el simulador o salir de él. No crea un vuelo en **Vuelos**.

![Repaso de un ejercicio con el recorrido y la lista de momentos](img/app/review-es.webp)

## Dibujar la zona de búsqueda

Con **Buscar** elegido:

- Rectángulo: 6 × 12, 8 × 16 o 9 × 20 m, o ajusta **Ancho** (4 a 9 m) y **Largo** (8 a 20 m, de 4 en 4). También puedes arrastrar sus tiradores en el mapa.
- Otra forma: pulsa **Dibujar otra forma** y marca de tres a ocho vértices tocando el mapa. Con teclado: flechas, **Intro** para poner uno y Retroceso para quitar el último. Con mando: **A** coge la cuadrícula, la cruceta mueve, **A** pone un vértice y **B** sale. Termina con **Usar esta forma**.

Si los lados se cruzan, hay vértices repetidos o la zona es demasiado estrecha, lo dice y no deja usarla. Si la zona no se puede recorrer en 45 s, avisa de cuántas pasadas dará tiempo a hacer. La zona no se guarda en ningún mapa ni se envía a ningún equipo.

## Con un equipo conectado

La página pasa a **Solo observación**: muestra la imagen, si hay **Vídeo**, **GPS** y **Visión**, y las detecciones confirmadas. **Abrir Visión** lleva a [Visión](vision.md); si falta un modelo, **Elegir un modelo** abre el catálogo. Autopilot no envía órdenes: el control es tuyo. Para volver a ensayar, desconecta antes el equipo.

## English

**Autopilot** is four exercises in the simulator. None of them moves a real drone: with a device connected it only watches. You need no drone, internet or models. Open it from the sidebar or with **F10**.

![Autopilot with Follow me chosen and the planned path on the photo of the clearing](img/app/autopilot-en.webp)

## What each exercise does

| Exercise | What happens | Lasts |
|---|---|---|
| **Follow me** | The drone follows a virtual pilot walking through the clearing. It knows their position: it does not recognise people | 45 s |
| **Watch** | The drone holds still looking at a point and a hiker crosses it at 5 s. The crossing is scripted: it tests no detector | 45 s |
| **Search** | The drone covers an area in passes 4 m apart. Passes are measured, not what the camera sees | up to 45 s |
| **Practise by hand** | You fly: hold your place, move 4 m north and come back, holding each position for 3 seconds | 60 s |

## Prepare and start

1. Choose the exercise. The map shows what will be flown.
2. Press **Prepare simulation**. If the simulator was not open, it opens.
3. In the cockpit, leave keys and sticks at rest and press **Start simulation** (or **Enter**, or **A** on the controller). **Cancel** does not start it.

You need to be flying in the simulator, with the assisted profile and its own camera. Otherwise Autopilot says so and offers the button that fixes it: **Use the assisted profile**, **Back to the simulator camera** or **Start again in the air**.

When an exercise ends, the drone and the virtual pilot stay where they were and the next one starts from there. If the manoeuvre cannot reach the end from that point, the main button becomes **Return to clearing**.

**Practise by hand** starts straight away with **Start practising** and works with any profile. The cockpit tells you which way to move. It scores up to 100 and takes off 5 each time you drift out of a position or crash. **Last time** keeps the score while Cometa is open.

## Interrupt

- **Take control**, **Space** or any stick input give you back control.
- **Lose the reference** rehearses what happens if the drone loses whoever it follows.
- Opening the menu or Pause, or the window losing focus, stops the manoeuvre.

A stopped manoeuvre does not resume: prepare another. **F9** leaves the simulator.

## Review

When it ends, press **Review** in the cockpit or **Review the last manoeuvre** in Autopilot. **F4** does the same once it ends and, during the manoeuvre, stops it and opens the review. You see the path on the map, the figures (distance to the pilot, how far it moved or complete passes) and a list of moments, such as **Simulated crossing**: press one to jump to it. The bar below plays the manoeuvre. **Fly it again** prepares the same one and, in Search, **Adjust the area** brings the shape back.

The path is kept in memory only. It is lost when you fly another exercise, delete it with **Delete the recorded path**, restart the simulator or leave it. It creates no flight in **Flights**.

![Review of an exercise with the path and the list of moments](img/app/review-en.webp)

## Draw the search area

With **Search** chosen:

- Rectangle: 6 × 12, 8 × 16 or 9 × 20 m, or set **Width** (4 to 9 m) and **Length** (8 to 20 m, in steps of 4). You can also drag its handles on the map.
- Another shape: press **Draw another shape** and set three to eight corners by tapping the map. With the keyboard: arrows, **Enter** to add one and Backspace to remove the last. With the controller: **A** takes hold of the grid, the D-pad moves, **A** adds a corner and **B** leaves. Finish with **Use this shape**.

If sides cross, corners repeat or the area is too narrow, it says so and will not use it. If the area cannot be covered in 45 s, it warns how many passes there is time for. The area is not saved on any map or sent to any device.

## With a device connected

The page turns to **Observation only**: it shows the picture, whether there is video, GPS and vision, and the confirmed detections. **Open Vision** goes to [Vision](vision.md); if a model is missing, **Choose a model** opens the catalogue. Autopilot sends no commands: control is yours. To rehearse again, disconnect the device first.
