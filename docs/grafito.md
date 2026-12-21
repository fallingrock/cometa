# Guía de la interfaz de Cometa

Cometa 1.13.4 utiliza el sistema de diseño Grafito 2.0. Esta guía describe los recorridos comprobados con el simulador y archivos locales.

[Guía de uso](uso.md) · [English guide](en/use.md) · [Menú y conexión](grafito-menu.md) · [Misiones y mapas](grafito-mapas.md) · [Autopilot y emisión](grafito-salida.md) · [Recursos y licencias](../crates/cometa/assets/grafito/README.md)

## Entrar, practicar y volver

1. Desde [Inicio](img/grafito/inicio.webp), usa **F9** para practicar. La cabina identifica el **Simulador**. Para ver los cuatro equipos, abre **Conectar dron** o pulsa **F1**. La conexión comienza al elegir uno.
2. En la cabina, el reloj abre Registro. El nombre Cometa permite volver a Inicio cuando la sesión lo admite. Con un enlace activo lleva a Conexión sin interrumpirlo. El menú está al otro extremo. El manual se encuentra en Ajustes, dentro de Atajos y Sistema.
3. Pulsa **F8** para ampliar la imagen y otra vez para volver. **H** cambia el HUD. En la demo, **Esc** permite pausar, continuar, reiniciar, practicar desde tierra, consultar ejemplos en simulador y salir. Si hay un diálogo abierto, primero se atiende el diálogo.
4. **F9** permite salir de la demo incluso desde el menú. Al salir se recupera la configuración anterior. Ni el minimapa de ejemplo ni el estado de la simulación constituyen telemetría de un equipo conectado.

![Cabina de la demo con accesos de vuelo, cámara y reloj](img/grafito/cabina.webp)

## Revisión por recorrido

Las capturas proceden de la app compilada. Las referencias de diseño son estados de un recorrido. Por ejemplo, el visor cambia de composición con el tamaño, el HUD y el estado de la cámara. Las pruebas de interacción cubren también estados que requieren una acción previa o entradas sintéticas.

| Tarea y entrada | Estado, recuperación y vuelta | Evidencia |
|---|---|---|
| Elegir sesión en Inicio | La firma completa queda en Inicio. En Conexión se distingue espera, cancelación, fallo y reintento. Los enlaces disponibles dependen del equipo. | [Inicio](img/grafito/inicio.webp) y [Conexión](img/grafito/conexion.webp) |
| Leer vídeo y telemetría en la cabina | Los controles de vuelo y cámara se sitúan a los lados. Una raya sustituye la lectura ausente. La imagen detenida tiene un aviso de recuperación. El reloj enlaza al registro. | [Cabina](img/grafito/cabina.webp), pruebas de geometría, alertas y estados de enlace |
| Ampliar la imagen y mover el HUD | F8 cambia el encuadre. Los indicadores esenciales siguen visibles al simplificar la vista. El editor permite ajustar el HUD con el teclado. | [Visor](img/grafito/visor.webp), pruebas de cinta de rumbo, REC y avisos |
| Pausar o salir de la práctica | Esc ofrece continuar o cambiar de ejercicio. La pausa intercepta las acciones que quedarían detrás. La salida se reconoce también por el texto. | Capturas de pausa y pruebas de Esc, F8, F9, reinicio y regreso |
| Fotografiar, grabar o ensayar la salida | Foto, REC y Emitir son acciones independientes. El tiempo de REC y el estado del ensayo se distinguen. Una interrupción permite reintentar o terminar. Esc cancela el cierre pendiente. | [Vídeo y emisión](grafito-salida.md), comprobaciones del reproductor y recuperación HEVC |
| Abrir el menú y ajustar controles | El idioma permanece al pie. Ajustes sigue a Asistente. Sistema es la última pestaña. Una ficha vuelve a la lista, y cerrar el menú recupera la sesión. | [Ajustes](img/grafito/ajustes.webp) y [revisión de menú](grafito-menu.md) |
| Configurar enlace, mando, calibración o banco USB | Sin mando hay un esquema y atajos. La calibración admite cancelar y se interrumpe al cambiar de dispositivo. El banco conserva su alcance de lectura. | [Mando](img/grafito/mando.webp) y pruebas de entradas sintéticas |
| Consultar visión, tienda, ejemplos, registro y asistente | Se diferencian falta de modelo, falta de imagen, motores disponibles y consultas externas. La tienda admite búsquedas por variante y conserva el filtro al volver. Los ejemplos no se presentan como detecciones. | [Tienda de modelos](img/grafito/vision.webp), [Asistente](img/grafito/asistente.webp) y [revisión de menú](grafito-menu.md) |
| Explorar el mapa, comparar capas y editar un plan | La fuente se cambia en el mapa. El gesto de pinza ajusta el zoom en Misiones y en el Estudio. La comparación conserva el encuadre. Sustituir puntos requiere confirmar. Si falta relieve operativo se indica y se limita la exportación. | [Comparador](img/grafito/map-compare.webp), [plan](img/grafito/map-plan.webp) y [revisión de mapas](grafito-mapas.md) |
| Revisar una sesión, sus gráficas y muestras | El historial conserva la selección. Al abrir el reproductor sin vídeo se ofrece el recorrido si hay posiciones. La cronología conserva huecos. La tabla y las gráficas comparten el instante. | [Gráficas](img/grafito/charts.webp), [CSV reproducible](examples/oaks.csv) y pruebas de saltos entre clips |
| Ensayar Autopilot | Misión, Voz y lenguaje, Visión y seguimiento, Memoria y Límites mantienen borradores por pestaña. La revisión de un cruce muestra un ejemplo fijo y devuelve a la pestaña de origen. El DJI Neo sigue bajo control manual. | [Autopilot](img/grafito/autopilot.webp) y [revisión de preferencias](grafito-salida.md) |
| Revisar confirmaciones, fallos y espera | El cierre de un ensayo requiere confirmación. Se conserva el estado al cancelar. Los avisos de vuelo y la confirmación de salida de una sesión activa siguen sujetos a las restricciones de la aplicación. | [Ensayo de cámara](img/grafito/emision.webp), pruebas de foco, cancelación y retorno |

![Visor con el simulador, el horizonte y el minimapa](img/grafito/visor.webp)

## Composición y accesibilidad

Se usan puntos lógicos. Las capturas Retina se reducen a la medida de la ventana para compararlas con las mesas de diseño a 1×. Se conserva la proporción de las imágenes. El área de vídeo indica el espacio disponible, que puede incluir bandas según el formato de la fuente.

| Ventana | Lado izquierdo y derecho | Cabecera | Pie | Área de vídeo | Eje de brújula, horizonte, Autopilot y velocidad vertical |
|---|---|---|---|---|---|
| 1280 × 800 | 148 cada uno | 66 | 94 | 984 × 640 | x = 640 |
| 960 × 600 | 132 cada uno | 66 | 78 | 696 × 456 | x = 480 |

En Ajustes, la columna lateral de 218 deja dos paneles de 490 separados por 18 en la ventana estándar. El modo compacto utiliza un lateral de 188, reduce los márgenes y mantiene el pie fuera del desplazamiento. Si el espacio útil baja de 694 puntos, los paneles se apilan.

El tema usa los [roles de Grafito](../crates/cometa/assets/grafito/tokens.json). El blanco identifica la acción principal, el azul hielo la selección, el verde menta la confirmación, el ámbar la precaución y el rojo el peligro o la parada. En el visor, los avisos se colocan bajo la brújula. Si hay un segundo mensaje, se reserva una franja encima de la telemetría. El botón de retorno explica si falta enlace, punto de retorno o permiso de control. Texto, símbolos y contornos acompañan al color. Las pruebas de tema cubren 4,5 a 1 en los pares de texto y 3 a 1 en los contornos esenciales, incluido el caso de una superficie sobre vídeo claro. Los colores de estado (hover/pressed, capas ENAIRE y copas) viven en el grupo `state` del mismo sistema. La revisión visual añade APCA (Lc ≥ 75 en texto pequeño) donde WCAG sobrestima el contraste sobre fondos casi negros. El objetivo mínimo de los controles es 44 × 44. Se probaron filas, botones, foco de teclado, retorno tras cancelar y etiquetas largas con las siete traducciones. En la cabina, Tab queda reservado al piloto para no disparar acciones de vuelo; el visor se abre con el botón Visor/Cabina o con F8. Menús, pestañas y avisos usan un fundido de 90–120 ms. El HUD, los instrumentos y las alertas de seguridad no se suavizan. **Ajustes → Sistema → Movimiento reducido**, `COMETA_REDUCED_MOTION=1` o la preferencia del sistema dejan el cambio inmediato. Las pruebas automáticas cubren el texto al 200 % y el retorno del foco en los diálogos.

Los indicadores sobre vídeo mantienen la placa `OVERLAY` y sombra en cuatro diagonales (además de las placas de los textos mono) para seguir siendo legibles sobre fondos NV12 claros u oscuros; no se sustituyen por texto directo sobre la imagen.

Inter se incluye en cuatro pesos. En macOS se utiliza Menlo del sistema para las cifras. Para mantener la geometría sin redistribuir Menlo se usa Geist Mono en Windows y en el HUD grabado. Las medidas de avance de los archivos de fuente permiten comparar ambas tipografías antes del redondeo del motor.

| Cadena | Tamaño | Menlo Bold | Geist Mono SemiBold |
|---|---|---|---|
| `12:34` | 17 | 51,17 | 51,00 |
| `−15°` | 22 | 52,98 | 52,80 |
| `+26,8` | 28 | 84,29 | 84,00 |

## Datos y límites

![Comparación de dos capas durante la reproducción de la ruta de ejemplo](img/grafito/map-compare.webp)

El mapa de El Encinar utiliza la ortofoto PNOA y el terreno MDT05 incluidos, del IGN/CNIG, CC BY 4.0, scne.es. Su inventario y perfil de muestra pertenecen a la simulación. Las capturas de revisión se hicieron sin enlaces físicos. Faltan la prueba nativa de Windows y Legion Go, la interacción táctil y con mando físico, el lector de pantalla y el repaso visual de ampliación al 200 %, contraste y foco en cada combinación de idioma y estado. Las pruebas automáticas ya cubren el 200 % y el foco de los diálogos; eso no sustituye ese repaso.

Los datos de Autopilot son de ejemplo. El esquema del cruce sustituye las fotografías privadas de evaluación. El ensayo de **Mayús+E** no abre un socket ni transmite vídeo. Una publicación consentida solo puede ir a `rtmp://127.0.0.1`, con la clave fuera de ajustes y de argv; RTMPS, WHIP y SRT se rechazan. No está autorizada en vuelo: no hay un p95 medido en la Legion Go y Cometa bloquea la publicación en vuelo. La voz local en F12 funciona en tierra y en la demo con consentimiento, audio en RAM y modelo opcional fuera del instalador; en vuelo queda desactivada. La clave del ensayo queda oculta y se descarta al terminar. El detalle está en [emisión](EMISION.md).

## Repetir las pruebas

Usa un perfil de prueba y una carpeta de vuelos vacía. Desde la raíz del proyecto, con FFmpeg disponible, ejecuta

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p cometa-core --no-default-features
python3 -B -X utf8 scripts/verify_flight_review.py
```

El sistema de diseño se valida desde su carpeta Sistema con `python3 -B generar.py --check` y `python3 -B -m unittest -v`. Los originales de FigCraft y la utilidad Emisor son materiales de revisión externos. La compilación de la aplicación usa los recursos incluidos en el repositorio.
