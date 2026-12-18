# Cometa OS · mockup v2

Rediseño integral de la plataforma `cometapp.org` + `app.cometapp.org` en **FigCraft**, antes de tocar código de producto. Sustituye al primer mockup (papel claro vs. panel grafito), que quedó rechazado por incoherente.

## Artefactos

- [cometa-os.figcraft](cometa-os.figcraft) — archivo nativo editable (10 páginas).
- [exports/](exports/) — render de cada página (1440 px de ancho).

## Concepto: un solo mundo

Landing, acceso, bitácora, vuelo, galería y cuenta son **la misma cabina de noche**. No hay dos superficies distintas: comparten paleta, tipografía, chapa biselada, topografía de fondo, luz de estado y una ruta naranja que actúa como hilo entre pantallas.

### Páginas

| # | Página | Qué resuelve |
|---|--------|--------------|
| 00 | **Sistema** | Viaje de 7 pasos, paleta, tipografía, componentes, flight strip y principios. |
| 01 | **Landing** | Hero con ticker de telemetría real del simulador, viaje "Un vuelo. Tres pantallas.", ticket de acceso a la nube, compatibilidad y descargas. |
| 02 | **Acceso** | Login Google/GitHub + código de equipo de 8 caracteres, con tira lateral `READ ONLY / PRIVATE / R2`. |
| 03 | **Historial** | Mapa de recorridos, cabina en vivo, sincronización, actividad de 14 días, incidencias, tira de misiones y resumen. |
| 04 | **Vuelo** | Vídeo con póster, instante seleccionado, mapa con cursor, historia del vuelo, tres gráficas comparadas, archivos y barra de reproducción. |
| 05 | **Galería** | Tira temporal, vídeos, fotos y avistamientos. |
| 06 | **Ficha** | Lightbox de avistamiento sobre la galería atenuada, con filmstrip, metadatos y acciones. |
| 07 | **Cuenta** | Identidad, uso real de la nube, tubería de sincronización, privacidad y acciones de sesión/borrado. |
| 08 | **Peligro** | Confirmación de borrado de cuenta escribiendo `ELIMINAR`; aclara que la copia local no se toca. |
| 09 | **Móvil** | Tres pantallas (landing, historial, vuelo) con tabs de 4 destinos; la landing pública no lleva tabs. |

## Ideas nuevas

- **Ruta como hilo:** la línea naranja del mapa es el mismo lenguaje de la landing, el vuelo y la galería.
- **Cabina en vivo dentro del historial:** luz de estado, batería, enlace, viento y GPS sin salir de la bitácora.
- **Historia del vuelo:** línea temporal de eventos (despegue, incidencia de telemetría, incidencia de vídeo, aterrizaje) que enlaza con el instante seleccionado.
- **Tubería de sincronización:** equipo → manifiesto → R2 privado → panel, en cuatro bloques.
- **Ticket de acceso:** la nube se presenta como un pase con código de equipo y sello de solo lectura.
- **Ticker de telemetría en la landing:** datos del simulador en vez de testimonios o métricas inventadas.
- **Confirmación destructiva explícita:** borrar cuenta exige escribir `ELIMINAR` y explica qué desaparece y qué no.
- **Móvil sin trampas:** tabs visibles, sin gestos ocultos; landing sin barra de panel.

## Sistema visual (paleta final: negro puro)

Aprobado el 18-dic-2026: el mockup y la implementación usan **negro puro** con naranja Flare y blanco cálido.

- **Paleta:** `ABYSS #000000`, `PINE #0B0B0B`, `MOSS #141414`, `MOSS2 #1D1D1D`, `LINE #1F1F1F`, `LINE2 #2F2F2F`, `CHART #F7F6F2`, `SAGE #C5C3BD`, `SAGE2 #8D8B85`, `FLARE #FF5A2A`, `FLARE2 #FF7B55`, `SKY #8FE3B0`, `ICE #9CCBFF`, `AMBER #FFB45C`, `RED #FF7D70`.
- **Tipografía:** Big Shoulders Display para titulares y cifras; Geist/Inter para producto; Geist Mono para telemetría, cuota y coordenadas.
- **Material:** chapa recortada (chaflán en esquinas de tarjetas y botones primarios); radios 6/8/10/12; bordes de 1 px; tarjetas `#0b0b0b` sobre negro.
- **Fondo:** negro puro con topografía tenue y brillo naranja muy suave en la esquina superior; nunca como textura decorativa arbitraria.
- **Movimiento:** una entrada por vista (opacidad + 10 px, 380 ms, ease-out, escalonada 40 ms), dibujo de ruta de 900 ms, pulso de cabina en vivo, modales con `scale(.975)` + opacidad, hoja inferior deslizante, hover solo en puntero fino y `prefers-reduced-motion` con solo opacidad. Implementado con CSS + WAAPI, sin librería de animación.

## Datos

- **Reales de la cuenta en producción:** 126,8 MB / 1 GiB (12%), 63 archivos, 28 avistamientos, 1 foto, 1 misión Wi-Fi sin GPS ni vídeo, sincronización 09:35.
- **Escenario de ejemplo:** las misiones 01–04 del historial y el vuelo de detalle sirven para enseñar los estados con GPS y vídeo; la misión Wi-Fi real solo tiene 104 muestras y 1:44 sin recorrido GPS.

## Decisiones de producto

- **Local primero:** sin cuenta, sin Internet, solo la carpeta de vuelos.
- **Nube opcional y de solo lectura:** copia, muestra y sincroniza; nunca vuela, graba ni cambia ajustes.
- **Una cuenta, una cuota:** Google y GitHub con email verificado comparten identidad; tokens solo como hash.
- **Cifras reales:** cuota, cola, actividad e incidencias salen de D1/R2; nada de métricas inventadas.

## Implementación posterior (fuera del mockup)

1. Tokens compartidos CSS en `site/landing.css` y `crates/cometa/assets/web/app.css`.
2. Landing con el recorrido del mockup y enlaces a login/cloud.
3. SPA del panel: navegación, historial, vuelo, galería, ficha, cuenta y borrado.
4. Móvil y QA en navegador (1440 y 390), estados vacíos, offline y `prefers-reduced-motion`.
5. Verificación del viaje completo: landing → acceso → dispositivo → historial → vuelo → galería → cuenta.

Este mockup no modifica código de producto.
