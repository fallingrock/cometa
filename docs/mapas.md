# Mapas

[English](#english)

En **Mapas** buscas un sitio, guardas la zona para verla sin conexión, preparas una ruta, comparas dos mapas y calculas cuánto verde tiene una foto. Ábrelo desde la barra lateral o con **Mayús+M**. **Volver a la cabina** te devuelve al vuelo y **Ocultar el panel** deja más sitio al mapa.

Los mapas solo dibujan lo que hay en este equipo. Internet se usa al descargar.

![Mapas en Explorar, centrado en El Encinar, con los mapas guardados en el panel](img/app/map-es.webp)

## Moverse por el mapa

| Con | Acercar y alejar | Desplazar |
|---|---|---|
| Trackpad de Mac | Dos dedos arriba o abajo | Haz clic y arrastra |
| Dedo | Pellizca con dos dedos | Arrastra |
| Ratón | Rueda | Arrastra |
| Teclado (con el mapa enfocado) | **+** y **−** | Flechas |
| Mando | Botones **Acercar** y **Alejar** | Con el mapa enfocado, **A** lo coge, la cruceta lo mueve y **B** lo suelta |

Si el mapa queda girado, **Norte arriba** lo endereza. La cruceta también mueve el foco entre botones; **A** pulsa y **B** vuelve.

El botón **Capas** cambia el fondo (**Mapa**, **Foto aérea**, **Topográfico**, según lo que tengas descargado) y enciende el **Relieve**, las **Zonas de ENAIRE** y el **Tráfico aéreo**. **3D** (**Ver en 3D**) inclina el mapa; la forma del terreno sale del relieve guardado. Las zonas y el tráfico se preparan en [ENAIRE](ENAIRE.md) y [ADS-B](ADSB.md).

## Explorar

- **Buscar un lugar**: escribe un pueblo, un país o unas coordenadas, como `40.4168, -3.7038`, y pulsa **Intro**. Funciona sin conexión. Están todos los pueblos de España y, del resto del mundo, los de más de 5.000 habitantes; valen también sus nombres en los idiomas de Cometa. Si uno no sale, usa sus coordenadas.
- **Ir a**: **Dron**, **Tú**, **Despegue** y **El Encinar, el campo del simulador**. Si un sitio no tiene posición, debajo dice qué falta. Sin posición en vivo aparece **Última posición del dron**, con la hora y la altura de la última vez.
- **Aquí**: toca un punto (un toque corto, sin arrastrar) o pulsa **Marcar el centro del mapa**. Verás las coordenadas (puedes copiarlas), a qué distancia está de ti, la **Altitud del terreno** (si tienes relieve), el **Viento** (si has activado el tiempo) y las zonas de ENAIRE de ese punto. No tener zonas en los datos no significa que se pueda volar.
- **Mapas guardados**: pulsa uno para ir a su zona. **Borrar el mapa** pide confirmación.

### Exportar una foto como imagen

En las fotos aéreas y los topográficos guardados, **Exportar como imagen** pide una carpeta y escribe una imagen (JPG o PNG) por cada hoja. Junto a cada una van `.pgw`, `.jgw` y `.prj` (EPSG:3857) para abrirla georreferenciada en un programa como QGIS.

## Descargar

1. Elige **Qué zona**: **Lo que ves** (mueve el mapa; se guarda lo que quede en el marco), **La ruta** (300 m a cada lado de la ruta del plan) o **España** (solo calles y caminos).
2. Marca **Qué guardar**: **Calles y caminos**, **Foto aérea**, **Topográfico** y **Relieve**. Cada uno dice cuánto ocupa. **Ya lo tienes** significa que no hace falta bajarlo.
3. Elige el **Nivel de detalle**: **Básico**, **Normal** o **Máximo**. En **Más opciones** puedes fijar el tamaño y el formato de las fotos y el detalle de calles y relieve.
4. Pulsa **Descargar**. Puedes parar con **Cancelar la descarga**; lo que ya ha llegado se queda.

Si una parte falla, las demás siguen y al final se dice cuál y por qué. Si la zona es demasiado grande o no cabe en el disco, acércate o baja el detalle.

## Planificar

Toca el mapa para poner el primer punto. Los puntos se vuelan en el orden en que los pones y se arrastran para moverlos. Sin puntero, usa **Poner un punto en el centro del mapa**. **Ver toda la ruta** encuadra el plan. El panel muestra puntos, kilómetros de ruta y minutos de vuelo. Con un dron en el aire, la ruta sale en naranja y lo ya volado, en blanco encima.

![Planificar con una ruta numerada y el perfil del terreno debajo](img/app/plan-es.webp)

- **Un punto**: tócalo en la lista o en el mapa. Puedes cambiar la **Altura sobre el despegue** (de 5 a 120 m), la **Espera en el punto** (de 0 a 600 s), **Marcar para foto** (el dron no dispara solo), la **Latitud y longitud**, **Traer al centro** o **Quitar el punto**.
- **Ajustes del vuelo**: **Nombre del plan**, **Altura de los puntos** para los que pongas después (o **Poner todos a** esa altura), **Velocidad** (de 1 a 15 m/s) y **Margen sobre el terreno** (de 2 a 50 m).
- **Cubrir una zona**: mueve el mapa hasta que el recuadro cubra la zona, ajusta la **Separación entre pasadas** y el **Giro de las pasadas** y pulsa **Rellenar el recuadro**. Si ya había puntos, pide confirmación.

### Perfil y tramos bajos

Debajo del mapa, el perfil compara el terreno con la ruta. Los tramos que pasan más cerca del suelo que el margen se marcan; **Ver el siguiente** salta de uno a otro. Sin relieve en la zona no se comprueba nada: pulsa **Descargar relieve**. El terreno del simulador es de ejemplo y no sirve para comprobar alturas. El perfil es una ayuda: no ve árboles, cables ni edificios.

### Guardar y exportar

**Guardar el plan** lo deja en la carpeta de vuelos. Pulsa el nombre del plan para abrir otro, crear un **Plan nuevo**, borrarlo o **Importar GPX**. El menú **Copiar, exportar o vaciar** tiene **Guardar una copia**, **Exportar GPX**, **Exportar KML** y **Quitar todos los puntos**. Si hay **Cambios sin guardar**, Cometa pregunta antes de descartarlos, también al salir.

GPX y KML llevan altura sobre el mar solo si el dron ha fijado su punto de casa y hay relieve; si no, salen en dos dimensiones. El GPX conserva la altura sobre el despegue. Al importar, Cometa solo admite GPX de hasta 4 MB con esa altura en cada punto, como los que exporta, y 5000 puntos como máximo.

### Subir al dron

Solo con un autopiloto MAVLink (ArduPilot o PX4) conectado, desarmado, en espera y en tierra.

1. Pulsa **Subir al dron**.
2. Lee el resumen: puntos, recorrido, altura máxima, tramos cerca del suelo y el [estado de las zonas de ENAIRE](ENAIRE.md).
3. Confirma con **Subir al dron**.

Sustituye la misión que tenga el dron y no la inicia: no arma, no despega ni cambia el modo de vuelo. Si cambias el plan o los datos de zonas después de leer el resumen, hay que volver a empezar. Se empieza desde la emisora o desde otra estación. En esta versión solo se han volado planes en simulación, con ArduCopter y PX4.

## Comparar

Elige qué va **A la izquierda** y **A la derecha** y arrastra la cortina. Con la cortina enfocada, las flechas la mueven un 1 %, con **Mayús** un 10 % e **Intro** la centra. **Ir a la hoja** lleva a una foto concreta. Si solo tienes el mapa, descarga antes la foto aérea o el topográfico con **Descargar una zona**.

![Dos mapas del mismo sitio separados por la cortina](img/app/compare-es.webp)

## Bosque

Elige una **Foto aérea** guardada y pulsa **Analizar la foto**. Verás qué porcentaje de la foto se ve verde y cuántas hectáreas son. **Marcar lo verde** lo tiñe en el mapa y **Abrir la imagen** abre el resultado.

Es una estimación por color, no un inventario. No cuenta árboles, no distingue árboles de matorral o hierba, y la sombra o el agua pueden confundirla. El resultado depende de la época en que se hizo la foto.

## De dónde salen los datos

| Datos | Fuente y licencia |
|---|---|
| Calles y caminos | © OpenStreetMap contributors (ODbL), extractos de Protomaps |
| Foto aérea | PNOA, IGN / CNIG, CC BY 4.0, scne.es. Solo España |
| Topográfico | MTN, IGN / CNIG, CC BY 4.0, scne.es. Solo España |
| Relieve | Terrarium de Mapzen en AWS: EU-DEM (Copernicus) y SRTM |
| Simulador | PNOA y MDT, IGN / CNIG, CC BY 4.0, scne.es; vienen con la aplicación |
| Mapa general y buscador | Natural Earth y GeoNames (CC BY 4.0); vienen con la aplicación |

El mapa muestra el crédito de lo que dibuja. Si publicas una imagen exportada, cita la fuente.

## English

In **Maps** you find a place, save an area to see it offline, prepare a route, compare two maps and estimate how much of a photo is green. Open it from the sidebar or with **Shift+M**. **Return to cockpit** takes you back to flying and **Hide the panel** gives the map more room.

The maps only draw what is on this computer. The internet is used when you download.

![Maps in Explore, centred on El Encinar, with the saved maps in the panel](img/app/map-en.webp)

## Moving around the map

| With | Zoom | Pan |
|---|---|---|
| Mac trackpad | Two fingers up or down | Click and drag |
| Finger | Pinch with two fingers | Drag |
| Mouse | Wheel | Drag |
| Keyboard (map focused) | **+** and **−** | Arrows |
| Controller | **Zoom in** and **Zoom out** buttons | With the map focused, **A** takes hold, the D-pad moves it and **B** lets go |

If the map is turned, **North up** straightens it. The D-pad also moves the focus between buttons; **A** presses and **B** goes back.

The **Layers** button changes the ground (**Map**, **Aerial photo**, **Topographic**, depending on what you have saved) and turns on **Relief**, **ENAIRE zones** and **Air traffic**. **3D** (**View in 3D**) tilts the map; the shape of the ground comes from the saved relief. Zones and traffic are set up in [ENAIRE](ENAIRE.md#english) and [ADS-B](ADSB.md#english).

## Explore

- **Find a place**: type a town, a country or coordinates, such as `40.4168, -3.7038`, and press **Enter**. It works offline. It has every village in Spain and, elsewhere, those above 5,000 people, also by their names in the languages of Cometa. If one does not come up, use its coordinates.
- **Go to**: **Drone**, **You**, **Take-off** and **El Encinar, the simulator field**. A place with no position says what is missing. Without a live position you get **Drone’s last position**, with the time and height last seen.
- **Here**: tap a point (a short tap, without dragging) or press **Mark the centre of the map**. You see the coordinates (you can copy them), how far it is from you, the **Ground elevation** (with relief saved), the **Wind** (if you turned weather on) and the ENAIRE zones at that point. No zones in the data does not mean you may fly there.
- **Saved maps**: press one to go to its area. **Delete the map** asks first.

### Export a photo as an image

For saved aerial and topographic maps, **Export as image** asks for a folder and writes one image (JPG or PNG) per sheet. Each comes with `.pgw`, `.jgw` and `.prj` files (EPSG:3857) so that it opens georeferenced in a program such as QGIS.

## Download

1. Choose **Which area**: **What you see** (move the map; what is inside the frame is saved), **The route** (300 m on each side of the plan’s route) or **Spain** (streets and paths only).
2. Tick **What to save**: **Streets and paths**, **Aerial photo**, **Topographic** and **Relief**. Each shows its size. **Already saved** means there is nothing to fetch.
3. Choose the **Level of detail**: **Basic**, **Normal** or **Maximum**. **More options** sets the size and format of the photos and the detail of streets and relief.
4. Press **Download**. **Cancel the download** stops it; what has already arrived stays.

If one part fails the others go on, and at the end you are told which one and why. If the area is too large or does not fit on the disk, zoom in or lower the detail.

## Plan

Tap the map to add the first point. Points are flown in the order you add them and can be dragged. Without a pointer, use **Add a point at the centre of the map**. **Show the whole route** frames the plan. The panel shows points, kilometres of route and minutes of flight. With a drone in the air, the route is orange and what has been flown goes over it in white.

![Plan with a numbered route and the terrain profile below](img/app/plan-en.webp)

- **A point**: press it in the list or on the map. You can change the **Height above take-off** (5 to 120 m), the **Wait at the point** (0 to 600 s), **Mark for a photo** (the drone does not shoot by itself), **Latitude and longitude**, **Move to centre** or **Remove the point**.
- **Flight settings**: **Plan name**, **Height of the points** for those you add afterwards (or **Set all to** that height), **Speed** (1 to 15 m/s) and **Margin above the ground** (2 to 50 m).
- **Cover an area**: move the map until the box covers the area, set **Space between passes** and **Pass angle** and press **Fill the box**. If there were points already, it asks first.

### Profile and low legs

Below the map, the profile compares the ground with the route. Legs that come closer to the ground than the margin are marked; **Show the next one** jumps between them. Without relief for the area nothing is checked: press **Download relief**. The simulator’s terrain is an example and cannot check heights. The profile is a help: it does not see trees, wires or buildings.

### Save and export

**Save the plan** keeps it in the flights folder. Press the plan’s name to open another one, start a **New plan**, delete one or **Import GPX**. The **Copy, export or clear** menu has **Save a copy**, **Export GPX**, **Export KML** and **Remove all points**. With **Unsaved changes**, Cometa asks before discarding them, also on quit.

GPX and KML carry height above sea level only if the drone has set its home point and there is relief; otherwise they are two-dimensional. GPX keeps the height above take-off. Import only accepts GPX files up to 4 MB with that height on every point, such as the ones Cometa exports, and at most 5000 points.

### Upload to the drone

Only with a MAVLink autopilot (ArduPilot or PX4) connected, disarmed, in standby and on the ground.

1. Press **Upload to drone**.
2. Read the summary: points, distance, highest point, legs close to the ground and the [state of the ENAIRE zones](ENAIRE.md#english).
3. Confirm with **Upload to drone**.

It replaces the mission on the drone and does not start it: it does not arm, take off or change the flight mode. If the plan or the zone data change after you read the summary, you start again. It is started from the radio or from another ground station. In this version plans have only been flown in simulation, with ArduCopter and PX4.

## Compare

Choose what goes **On the left** and **On the right** and drag the curtain. With the curtain focused, the arrows move it 1 %, with **Shift** 10 %, and **Enter** centres it. **Go to the sheet** takes you to one photo. If you only have the map, first get the aerial or topographic one with **Download an area**.

![Two maps of the same place split by the curtain](img/app/compare-en.webp)

## Forest

Pick a saved **Aerial photo** and press **Analyse the photo**. You get the share of the photo that looks green and how many hectares that is. **Mark the green** tints it on the map and **Open the image** opens the result.

It is an estimate by colour, not an inventory. It does not count trees, it cannot tell trees from scrub or grass, and shadow or water may mislead it. The result depends on the season the photo was taken.

## Where the data come from

| Data | Source and licence |
|---|---|
| Streets and paths | © OpenStreetMap contributors (ODbL), Protomaps extracts |
| Aerial photo | PNOA, IGN / CNIG, CC BY 4.0, scne.es. Spain only |
| Topographic | MTN, IGN / CNIG, CC BY 4.0, scne.es. Spain only |
| Relief | Mapzen Terrarium on AWS: EU-DEM (Copernicus) and SRTM |
| Simulator | PNOA and MDT, IGN / CNIG, CC BY 4.0, scne.es; bundled |
| Overview map and search | Natural Earth and GeoNames (CC BY 4.0); bundled |

The map shows the credit of what it draws. If you publish an exported image, credit the source.
