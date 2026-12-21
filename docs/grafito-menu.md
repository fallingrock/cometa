# Guía y revisión del menú de Cometa

Abre **Menú** en la cabina. La columna izquierda permite cambiar de sección sin perder la vista de la sesión. La cruceta vertical sigue el mismo orden que las teclas de función. Con el teclado, Tab mueve el foco e Intro activa el control. **Cerrar** devuelve a la cabina. El nombre Cometa abre Inicio cuando el estado de la sesión lo permite.

![Ajustes de vuelo con dos columnas y el idioma al pie del menú](img/grafito/ajustes.webp)

El idioma se cambia al pie de la columna izquierda o en **Ajustes → Sistema**. El **Manual de Cometa** está en Sistema y Atajos. F8 pertenece al visor y F9 al simulador. Durante la demo, el pie muestra su estado y ofrece una única salida con F9, incluso si se ha desplazado la página.

En la tienda y durante la edición de la zona de práctica, la columna lateral se retrae para dejar sitio al contenido. Usa la flecha de la esquina superior izquierda para volver a Visión o Misiones. El pie conserva los controles de sesión.

## Recorridos de revisión

| Entrada | Qué se puede comprobar | Estado y vuelta |
| --- | --- | --- |
| F1 · Conexión | DJI Neo presenta el estado del enlace y las comprobaciones por separado. BETAFPV conserva Equipo y Laboratorio. Betaflight abre el banco USB. MAVLink indica el alcance de las pruebas. | Buscar, cancelar o reintentar según el estado. Ningún enlace físico se da por validado en esta revisión. La demo ofrece su propia vista sin selector de equipos. |
| F2 · Visión | La tienda combina tarea, formato y búsqueda por modelo o variante. Al seleccionar una fila aparece su ficha. **Descargar** instala el único peso y **Ver opciones** permite elegir entre varios. La selección por sí sola no descarga archivos. | **Volver a la tienda** mantiene la consulta. La cancelación sigue accesible en la lista. **Verificar archivos** permite identificar pesos dañados, aunque estén inactivos. |
| F2 · Ejemplos | Abre una de las imágenes de ejemplo y consulta el modelo asociado. | Las imágenes ilustran el uso. La tienda ofrece 12 fichas. De ellas, 11 permiten descargar 21 pesos y BAMBI admite importación local. Consultar una ficha conserva los archivos instalados. |
| F3 · Registro | Busca una hora o mensaje, filtra por gravedad mínima y abre una fila para leer el texto completo. | El estado vacío permite restablecer filtros. **Copiar**, **Guardar** y **Enviar** usan el mismo paquete redactado (resumen y registro técnico en inglés); **Enviar** abre una vista previa y la incidencia de GitHub que envías tú. |
| F4 · Misiones | Historial, Mapa, Reproductor y Gráficas comparten la cabecera. Usa dos dedos sobre el mapa para ajustar el zoom. En desarrollo aparece **Simulación local** cuando hay una maniobra que revisar. | Cambiar de página conserva la misión elegida. El mapa y el reproductor ocupan vistas independientes. |
| F5 · Mando | Sin mando se muestra un esquema orientativo y el acceso a Atajos. Con muestras de entrada se presentan ejes, gatillos y botones. | La calibración señala el progreso y permite cancelar. Un cambio de dispositivo cierra el asistente. Los cambios de perfil mantienen las restricciones de la sesión. |
| F6 · Asistente | Compara el servicio local y los proveedores externos antes de elegir. Se informa de los datos compartidos. | Si falla el listado de modelos se admite la entrada manual. Cambiar de proveedor descarta la lista anterior. Se puede detener una respuesta en curso. |
| F7 · Vuelo | Selecciona un perfil distinto y revisa sus valores antes de **Aplicar** o **Cancelar**. Ajusta la respuesta del mando y consulta la asignación de ejes. | **Guardar como** conserva un perfil propio. **Restablecer** recupera los valores del perfil seleccionado. Los accesos a Mando y Seguridad no alteran los valores. |
| F7 · Otras páginas | Seguridad agrupa límites y GPS. Vídeo conserva captura, grabación, recuperación y ejemplos. Práctica contiene la configuración de simulación. Enlaces reúne vídeo externo y radio. | La búsqueda admite palabras sin acentos. Elegir otra categoría limpia la consulta. Atajos y Sistema dan acceso al manual. Sistema reúne versión, actualizaciones, diagnóstico y licencias. |
| F10 · Autopilot y Mayús + E · Emisión | En desarrollo, prepara una maniobra desde Misión y confírmala en el visor. Con equipo conectado, F10 muestra el estado de las fuentes disponibles. Emisión también se abre desde Ajustes. | Son ensayos locales. [Guía, alcance y pruebas de ambos recorridos](grafito-salida.md). |

## Evidencia y límites

Las referencias de Grafito se comparan en puntos lógicos. A 1280 × 800 el lateral ocupa 218 puntos y el área de trabajo con pestañas mide 998 × 628. Las dos columnas miden 490 puntos con 18 de separación. A 960 × 600 el lateral mide 188 puntos y quedan 732 × 476 para el contenido. Por debajo de 694 puntos útiles los paneles emparejados se apilan. Las pestañas largas tienen desplazamiento horizontal y el contenido vertical nunca ocupa el pie.

Se revisaron capturas nativas locales de Conexión, Visión, Tienda, Registro, Mando, Asistente y Ajustes a los dos tamaños. El contraste y la tipografía dependen del tema compartido. Los contornos, el subrayado, los textos y los símbolos distinguen selección y estados. La prueba de idiomas mide los títulos de Ajustes en los siete idiomas con las fuentes de la app.

Las pruebas de interacción usan datos aislados. Comprueban las teclas, la navegación con foco, el tamaño de las filas, los accesos de Vuelo y la apertura y vuelta de una ficha por encima del pie. La calibración recibe entradas sintéticas. Para repetirlas desde la raíz del repositorio se pueden usar estos comandos.

```sh
cargo test --locked -p cometa -- menu:: pad_wizard:: models::
cargo test --locked -p cometa --test integration -- ui_density:: i18n_coverage::
```

Quedan pendientes la revisión de cada traducción con ampliación al 200 %, lector de pantalla, interacción táctil y mando físico en Windows y macOS. El ensayo local tampoco certifica conexiones con equipos reales, descargas externas ni consultas a proveedores. Las pruebas no publican vídeo.
