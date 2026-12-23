# La interfaz de Cometa

Guía para quien quiera cambiar una pantalla o añadir otra. Para el resto del programa, ver [arquitectura.md](arquitectura.md); para compilar y enviar cambios, [CONTRIBUTING.md](../CONTRIBUTING.md); para el uso, [uso.md](uso.md).

La interfaz es una página (Preact, TypeScript y Tailwind v4, en `ui/`) dentro de una ventana nativa: WKWebView en macOS y WebView2 en Windows, con `tao` y `wry`. La página va compilada dentro del ejecutable y la sirve el propio Cometa en `127.0.0.1`. No hay navegador que instalar, ni servidor remoto, ni petición alguna a Internet para dibujarla.

Hasta la 1.13.4 la interfaz era egui. Aquel límite («en la app no se añaden runtimes web ni dependencias JS», plan de la 1.6) ya no rige: se cambió para poder diseñar de verdad la tipografía, los mapas, la accesibilidad y las pantallas pequeñas.

## Quién decide qué

**Rust decide; la página enseña.** Permisos, márgenes, espacio aéreo, si un botón puede pulsarse y por qué no: todo eso lo calcula la aplicación. Una orden de la página pasa por las mismas puertas que una tecla o un botón del mando.

```
 hilo principal          hilo de la app (60 Hz)              hilos del servidor
┌───────────────┐   ┌──────────────────────────────┐   ┌──────────────────────────┐
│ shell.rs      │   │ bridge/mod.rs + app/*.rs     │   │ bridge/server.rs         │
│ ventana, menú,│◄─►│ teclas, mando, órdenes,      │◄─►│ página, imágenes, teselas│
│ zoom, cierre  │   │ rebanadas de estado          │   │ y un WebSocket           │
└───────────────┘   └───────────────┬──────────────┘   └────────────┬─────────────┘
                                    │ Snapshot / acciones           │ ws + http local
                             sesión de vuelo                  página (`ui/`)
```

| Pieza | Qué es | Dónde |
|---|---|---|
| **Rebanada** | Un trozo de estado con nombre. Se calcula solo mientras una pantalla lo pide y se envía solo si cambió. Corre en el hilo que vuela: mucho menos de 1 ms y nada de disco, red ni decodificar. | `slice("nombre", ms, fn)` · `useSlice('nombre')` |
| **Orden** | Algo que el usuario pide, con la intención explícita (`{on: true}`, nunca «alternar»). Con una confirmación de vuelo en pantalla solo pasa `confirm`. | `command()` de la zona · `ask()` y `call()` |
| **Préstamo** | Archivos e imágenes por dirección (teselas, miniaturas, fotos). Se guardan en caché un día: si cambia el contenido, cambia la dirección. | `host.lend("nombre", …)` |
| **Imagen** | Vídeo y mundo del simulador en binario, con una cabecera de 12 bytes y un canal (principal, segunda cámara, reproductor). La página confirma cada imagen: si va lenta, se saltan, no se acumulan. | `Outbox` · `bridge/video.ts` |

Cada zona de la aplicación es un archivo de `crates/cometa/src/app/` que exporta `ZONE` (rebanadas, órdenes y escenas de prueba) y una carpeta de `ui/src/` con sus tipos y pantallas.

### Seguridad

La página puede volar un dron, así que:

- La dirección lleva un secreto de 256 bits que solo conoce la ventana. Sin él, todo responde 404. Se comprueban también el `Host` y el origen, y la CSP impide cargar nada de fuera.
- Solo hay una página a la vez. Si se abre otra, le quita el enlace a la primera.
- Una página que deja de hablar no sujeta ninguna tecla: pasado el mismo plazo que ya usa el hilo de vuelo para un teclado mudo, los ejes vuelven a neutro y hace falta pulsar de nuevo.
- Si la página muere, la aplicación sigue volando y la vuelve a cargar sola.
- La página no recibe rutas del disco, claves ni contraseñas.

## Trabajar en ella

Hace falta Node 24 y pnpm. **Para compilar Cometa no**: la página compilada (`crates/cometa/assets/ui`) va en el repositorio.

```sh
cd ui
pnpm install --frozen-lockfile
pnpm dev            # la interfaz sola, con datos simulados: http://localhost:5173/?mock=flying
pnpm check          # formato, lint y tipos
pnpm test
pnpm build          # escribe crates/cometa/assets/ui: va en el mismo commit
pnpm screens        # todas las pantallas en 7 idiomas y 5 tamaños (necesita Chrome)
```

`?mock=` elige la situación (`flying`, `ground`, `flying,lost`, `whoop`…), `&page=` la página y `&page=kit` enseña el muestrario de piezas.

Contra la aplicación real, sin su ventana y con recarga al guardar:

```sh
COMETA_NO_WINDOW=1 cargo run -p cometa -- --demo     # una compilación de depuración escribe su dirección
COMETA_UI='http://127.0.0.1:PUERTO/SECRETO/' pnpm dev
```

`ui/scripts/drive.mjs` recorre la aplicación real pulsando y escribiendo, y `ui/scripts/shots.mjs` hace capturas. `ui/scripts/pictures.mjs` rehace con la aplicación real, en cada idioma, las imágenes de las guías (`docs/img/app/`) y el vídeo de la portada (`docs/img/demo*.mp4`; para el vídeo hace falta `ffmpeg`): ejecútalo cuando cambie una pantalla que salga en ellos.

### Añadir una pantalla

1. En Rust, las rebanadas y órdenes de la zona, con una prueba por cada regla que pueda romperse y unas `scenes` que juntas enseñen todas las formas de los datos.
2. En `ui/src/<zona>/types.ts`, sus tipos. `null` significa «sin dato» y se pinta «—», nunca cero.
3. En `ui/src/mock/<zona>.ts`, los datos simulados: vacío, cargando, con error, lleno y extremo.
4. La pantalla, con las piezas de `ui/src/kit/`.
5. Los textos en español dentro de `t('…')`, y su traducción a los otros seis idiomas en `crates/cometa/assets/i18n/ui.tsv`: una fila por texto, en orden alfabético.
6. Una línea por situación en la lista `SCREENS` de `ui/scripts/screens.mjs`.

### Lo que se comprueba solo

- **El contrato entre los dos lados.** `cargo test -p cometa the_page_knows` escribe en `ui/test/states.ts` la forma real de cada rebanada en muchas situaciones, y TypeScript la rechaza si un tipo de la página dice otra cosa.
- **Los textos.** Una prueba falla si a un texto de la página o de Rust le falta alguno de los siete idiomas, si los huecos `~` no coinciden o si una fila ya no la usa nadie.
- **El aspecto.** `pnpm screens` abre cada pantalla en los siete idiomas a 640×400, 800×500, 960×600, 1280×800 y 1920×1080, y avisa de textos cortados o pegados al borde, elementos tapados o fuera de su sitio, botones sin nombre y errores de la consola. Otra prueba mide el contraste de la paleta.
- **La ventana.** `scripts/verify.sh` y el CI de macOS y de Windows abren la ventana de verdad y esperan a que la página diga que ha dibujado.

## Diseño

El mundo es una cabina de noche, el mismo de [cometapp.org](design/README.md): negro puro, blanco cálido, chapa con dos esquinas cortadas y líneas finas. Titulares y cifras, en Big Shoulders; lo demás, en Geist. Los valores viven en `ui/src/app.css` y no hay otros: Tailwind no trae aquí ni colores ni tamaños por defecto.

- **El hilo naranja** es la firma: la altura del vuelo, la ruta en el mapa, el avance de un trabajo, el sitio donde estás. No es nunca un estado ni un adorno.
- **Un botón blanco por pantalla**, el de lo que se viene a hacer. El rojo queda para lo irreversible y para el vuelo.
- **Los colores dicen algo**, y siempre junto a un texto o un icono: verde, bien; hielo, información o simulador; ámbar, atención; rojo, peligro.
- **Un momento por pantalla**: una imagen, un mapa o un dibujo a escala con el dato en vivo, y a su lado controles callados. Sin rejillas de tarjetas iguales, insignias, sombras ni degradados.
- **Tamaños**: ventanas de 960×600 o más, con zoom de hasta el 200 %. La ventana lo limita para que la página nunca baje de 640×400, y para lo estrecho están las variantes `compact:`, `tight:` y `short:` de `app.css`. Texto de 13 px o más (12 solo en créditos y marcas) y controles de 44×44 o más; en vuelo, 56.
- **Entradas**: ratón, dedo, teclado y mando. La cruceta mueve el foco al control más cercano, A lo pulsa y B vuelve. Nada existe solo al pasar el ratón.
- **Movimiento**: solo el que explica algo, y ninguno si el sistema pide movimiento reducido.
- **Textos**: español llano y con tildes, en frase normal. Un botón dice lo que hace. Un error dice qué ha pasado y cómo se arregla. Un dato viejo se dice que es viejo.
