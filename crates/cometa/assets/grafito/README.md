# Grafito 2.0 en Cometa

La aplicación incluye los recursos en el binario. No consulta FigCraft, un navegador o una fuente remota durante el arranque.

* `tokens.json` y `cometa.rs` comparten la paleta de Grafito 2. Mantén sincronizados los valores sRGB y los roles de ambos archivos. El tema convierte sus colores RGBA a los de egui. La geometría usa puntos lógicos.
* `Cometa.svg`, `Cabina.svg`, `Cabina-compacta.svg`, `Icono.svg` y `Simbolo-pequeno.svg` proceden de Marca. Conservan los trazados, márgenes y proporciones. [El pintor](../../src/brand.rs) utiliza sus PNG transparentes a 3×. El icono está en el directorio de recursos de la aplicación.
* `Encinar.svg` recoge exclusivamente los trazados y veladuras del relieve en la mesa de Inicio. El PNG se rasteriza a 1,5× para limitar la textura a 1920 píxeles. La palabra, los controles y los textos se componen aparte.
* `lucide.svg` reúne 25 originales de trazo en orden alfabético. Cada glifo tiene 24 unidades más dos de margen por lado. El atlas a 2,5× permite colorearlos con los roles del tema. Se distribuye con el [aviso de Lucide](Lucide.txt).
* `Embalse.jpg` es la imagen de ejemplo incluida en el diseño. Solo aparece como ejemplo identificado en los ensayos de cámara.
* Los PNG se prepararon con resvg. Para actualizar una textura, conserva el área de dibujo del SVG y el factor indicado. Comprueba en la cabina el ajuste a 1× y 2× antes de sustituirla.

La interfaz usa Big Shoulders, Geist y Geist Mono; el chino sale de la fuente del sistema. El panel web usa Inter. Consulta las licencias de [Big Shoulders](../fonts/OFL-BigShoulders.txt), [Geist](../fonts/OFL.txt) e [Inter](../fonts/OFL-Inter.txt). Las imágenes de vídeo grabadas usan Geist Mono en todas las plataformas para conservar su geometría.
