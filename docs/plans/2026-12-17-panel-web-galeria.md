# Panel web, sobre el mockup final

17 de diciembre de 2026. Vía paralela al [plan de vuelo (rev. 8)](2026-12-17-autopilot-plan-definitivo.md). El navegador no vuela.

La forma sale de `cometa-final.figcraft` (página **20 · Panel web y móvil**) y del kit de las páginas **14 · Sistema de diseño** y **15 · Identidad**, en `docs/mockups/` del workspace de trabajo (fuera de este repositorio). Lo cerró el hilo [Verify Figcraft Access](t3-thread://v2/ec4c304d-1a15-40af-98f3-71fd02556474/42f6725c-8290-4124-b491-1ce3f40a4025) el 17 de diciembre, con `verify_f4.py` y `verify_borders.py` en verde. Los informes de esa pasada están en `research_notes/menus-final-2026-12-17/` (también en el workspace).

## Lo que ya está dibujado

Se implementa esto. No se redibuja la carcasa.

| Marco | Id | Tamaño | Qué fija |
|---|---|---|---|
| Web · Historial | 2 | 1440×1024 | Lateral, mapa con **todos** los recorridos, tabla, resumen, actividad, incidencias |
| Web · Vuelo | 2790 | 1440×1024 | Banda de cifras, recorrido, cursor común, tres gráficas, archivos con fila MP4 |
| Móvil · Historial | 5352 | 390×844 | La misma lista en el teléfono |
| Móvil · Vuelo | 27668 | 390×844 | Cifras, recorrido, instante, gráficas, archivos |
| Móvil · Drawer abierto | 25739 | 390×844 | El lateral del escritorio, como cajón |
| Móvil · Sheet filtros | 26673 | 390×844 | Rango 7 d / 30 d / Todo y fuente, con «Aplicar filtros» |
| Grafito para web | 6290 | 1440×720 | Póster del sistema web |
| Movimiento | 6397 | 1440×900 | Entrada 320 ms y trazo de ruta 900 ms |
| Panel web · pendientes | 28497 | 640×420 | La lista de siete puntos. No es una pantalla de producto |

El lateral dibujado tiene dos destinos: **Historial** y **Vuelo**. En el teléfono la barra inferior también tiene esos dos, y nada más. El cajón repite el lateral (este equipo, buscar, fuentes, sesión, Exportar). Los filtros del teléfono son una hoja, no una fila de botones metida en la lista.

El mapa de «todos los vuelos» ya está en Historial: varios recorridos en la misma carta, con nombre y número de misiones. La app de hoy solo pinta el último. El trabajo es alcanzar ese marco, no abrir otra página de mapa.

En Vuelo, el archivo MP4 ya tiene su fila y el estado «no generado · se genera en la app». El reproductor con avance por rangos sigue siendo el de la misión, limpio o con HUD cuando existan los dos.

## Reglas del kit (página 14)

Salen de los marcos *Color y tipografía* (23594), *Controles y estados* (23654), *Botones · énfasis y estados* (27763) y *Espaciado, radios y elevación* (28521), alineados con `tokens.json` y con `assets/web/app.css`.

- Rejilla de 4. Radios por rol: 4 chip, 7 badge, 8 botón, 10 panel, 14 modal.
- Control y chip: relleno `#1D2025`, borde `#414851`.
- Segmentado: `#101317` con `#676C74`. El tramo activo es blanco `#F7F9FA` con tinta `#0D1014`, sin borde, sombra `[0, 3]` radio 10.
- Tarjetas: filete `#2B3038`, solo para separar. El acento de la ruta es la cinta, no un botón.
- Superficies de mapa: `#090B0E` con borde `#414851`. Puntos de terreno a 1×1, `#A6B1C0` al 16 %, paso 17. El `#24323D` que queda en móvil y en el póster es deuda del kit, no un segundo terreno.
- Tres elevaciones: plana con borde, elevada con sombra, modal. La sombra solo marca lo que flota.
- Tipografía entera. Cifras en Geist Mono. Inter en la interfaz. Tamaños por debajo de 10 px no vuelven.
- Pie: «Cometa 1.8.0 · Grafito 1.0». (El mockup se dibujó con 1.7.1; la app viva lleva la versión actual).

Botones con cinco estados (reposo, hover, pulsado, enfoque, desactivado) y tres énfasis (contenido, contorneado, texto), como el marco de botones. Un control de vuelo no entra en esta página.

## Los siete puntos, encajados en esos marcos

El marco 28497 los lista. Ninguno de los cuatro últimos tiene pantalla propia todavía. Se construyen con la carcasa de arriba.

1. **Catálogo.** Fotos `foto-*.png` en la raíz de la carpeta de vuelos, tríos de avistamiento `NNN.png` + `NNN-mini.png` + `NNN.json`, y `clean.mp4` / `hud.mp4` dentro de la misión. La misma comprobación de hoy: el archivo queda dentro de la carpeta. Un `..` no se sirve.
2. **Galería.** Tres estantes en una sola vista: vídeos, fotos, avistamientos. Ficha a pantalla oscura, filtros 7 d / 30 d / Todo (el segmentado del Historial, y en el teléfono la hoja 26673), vacío con una frase. En el escritorio entra como tercera fila del lateral, con el mismo alto y el mismo estado activo en hielo. En el teléfono no se añade una tercera pestaña: se abre desde el cajón 25739, y la barra inferior sigue en Historial y Vuelo.
3. **Vídeo de la ficha.** El reproductor que ya avanza por rangos. Limpio o con HUD si los dos archivos están. La fila «no generado» del marco 2790 se queda.
4. **Mapa de todos los vuelos.** Es el mapa del marco 2, no una sección nueva. Cada trazo abre su vuelo.
5. **Comparar dos vuelos.** Misma gráfica de altitud y batería del marco 2790, con el cursor común. Dos misiones, una escala. Sin marco nuevo de navegación.
6. **Cabina en vivo, solo lectura.** Batería, enlace, viento y el aviso de ENAIRE, en una tarjeta del Historial cuando la app está abierta. Sin despegue, sin sticks y sin SEGURO. La cabina de vuelo dibujada en la página 01 es la de la app, no una pantalla web de mando.
7. **Guía.** `docs/PANEL-WEB.md` se actualiza cuando esto esté en la app, no antes.

## Contrato que el mockup ya repite

Solo lectura, en el chip de la cabecera y en el móvil. El panel no graba, no cambia ajustes y no escribe la carpeta de vuelos. Una miniatura de vídeo que haya que calcular vive en memoria del proceso. La cuadrícula de la galería muestra hora y misión; la coordenada precisa se abre en la ficha, igual que el mapa. Sigue sin nube y sin HTTPS propio en la red local.

## Orden

- [x] Llevar la app a los marcos que ya existen: Historial con todos los recorridos, Vuelo con fila MP4, móvil con dos pestañas, cajón y hoja de filtros. Radios, bordes y pie como el kit. Pie actualizado a «Cometa 1.8.0 · Grafito 1.0».
- [x] Catálogo y `GET /api/media`, con la puerta de la carpeta (`data.rs::media`, `resolve_media`; `GET /api/media/photo/...` y `GET /api/media/sighting/<sesión>/<id>[/mini]`).
- [x] Galería en el lateral del escritorio y en el cajón del teléfono. Tres estantes, ficha oscura, filtros del marco 26673.
- [x] El vídeo de la ficha reutiliza el reproductor por rangos (limpio/HUD sobre `/api/file/<misión>/video-clean|hud`).
- [x] Comparar dos vuelos sobre las gráficas del marco 2790 (misma escala, cursor común; selector en Telemetría).
- [x] Tarjeta de cabina en vivo, solo lectura, en Historial (`GET /api/live`, snapshot desde `app.rs::publish_panel_live`).
- [x] Actualizar `docs/PANEL-WEB.md`.

## Estado 1.8.0

Implementado en el árbol de trabajo del 17-dic-2026 (sin publicar). Archivos: `crates/cometa/src/web_panel/{data,http,mod}.rs`, `crates/cometa/src/app.rs` (publicación del snapshot en vivo), `crates/core/src/sightings.rs` (`#[serde(default)]` en `model`), `crates/cometa/assets/web/{index.html,app.css,app.js}` y `docs/PANEL-WEB.md`. Endpoints nuevos: `GET /api/media`, `GET /api/media/photo/<archivo>`, `GET /api/media/sighting/<sesión>/<id>[/mini]`, `GET /api/live`. El catálogo enlaza cada medio con su misión cuando el diario lo reconoce (adjuntando misiones); expone `partial` en vídeos y `origin`/`source` en avistamientos (fuente de la misión). Los avistamientos antiguos sin `model` vuelven a entrar.

Verificación local: `cargo test -p cometa web_panel` (11 pruebas: catálogo, contención, rutas, Range, emparejamiento, solo lectura y `/api/live`) y comprobación puntual en navegador (Playwright/Brave headless, fuera de la suite del repo) con un servidor simulado de datos sintéticos a 1440×1024 y 390×844: Historial, Vuelo, comparar, Galería, ficha, filtros, cajón y hoja de filtros, sin errores de consola. Límites conocidos en `docs/PANEL-WEB.md` (sin caché de catálogo entre peticiones, sin miniaturas de vídeo del servidor, un solo track clean/hud por misión en la vía de detalle, sin hardware físico).

## Fuera de esta vía

Armar, despegar, grabar, escribir la carpeta, cuentas, nube y un enlace sin el código de emparejamiento. La etiqueta BETA del autopilot no se repite aquí.

Siguen sin marco, y no bloquean esta vía: planificador de Autopilot, emisión reintentando, diálogos de confirmación y las teclas de función (lo que el mockup dejó como fase siguiente). El terreno `#24323D` del móvil y del póster se unifica con el punto `#A6B1C0` cuando se toque el kit, no dentro de la galería.
