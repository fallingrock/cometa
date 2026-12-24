import type { SettingsPage, Source } from '../bridge/types'
import { msg } from '../lib/t'
import type { Find } from './types'

/** The pages in the order of the list. */
export const PAGES: { id: SettingsPage; title: string }[] = [
  { id: 'flight', title: msg('Vuelo') },
  { id: 'pad', title: msg('Mando') },
  { id: 'safety', title: msg('Seguridad') },
  { id: 'zones', title: msg('Espacio aéreo') },
  { id: 'video', title: msg('Vídeo') },
  { id: 'practice', title: msg('Simulador') },
  { id: 'links', title: msg('Panel web y nube') },
  { id: 'stream', title: msg('Emisión') },
  { id: 'system', title: msg('Sistema') },
  { id: 'keys', title: msg('Teclas') },
  { id: 'log', title: msg('Registro') },
]

/** What the search reaches: the `id` of a row, its name and other words for it. */
const FIND: Record<SettingsPage, Find[]> = {
  flight: [
    { id: 'gain', title: msg('Velocidad máxima'), words: msg('ganancia sensibilidad rapidez') },
    { id: 'expo', title: msg('Suavidad en el centro'), words: msg('expo curva suave') },
    { id: 'deadzone', title: msg('Zona muerta'), words: msg('palanca deriva holgura') },
    { id: 'mode', title: msg('Modo de las palancas'), words: msg('mando mapeo izquierda derecha') },
    { id: 'invert_throttle', title: msg('Invertir el gas') },
    { id: 'invert_yaw', title: msg('Invertir el giro'), words: msg('guiñada') },
    { id: 'invert_pitch', title: msg('Invertir adelante y atrás'), words: msg('cabeceo') },
    { id: 'invert_roll', title: msg('Invertir de lado'), words: msg('alabeo') },
    { id: 'profiles', title: msg('Perfiles'), words: msg('primer vuelo fauna bosque guardar') },
  ],
  pad: [
    { id: 'input_source', title: msg('Mando o teclado'), words: msg('control fuente') },
    { id: 'pad_check', title: msg('Comprobar que todo responde'), words: msg('botones calibrar prueba') },
    {
      id: 'pad_wizard',
      title: msg('Enseñarle mi mando'),
      words: msg('asistente calibrar asignar botones radio'),
    },
    { id: 'rumble', title: msg('Vibración') },
  ],
  safety: [
    { id: 'gps_takeoff_min', title: msg('Satélites necesarios'), words: msg('gps despegar') },
    { id: 'gps_stable_s', title: msg('GPS estable antes de despegar') },
    { id: 'no_gps', title: msg('Volar sin GPS'), words: msg('interior') },
    { id: 'geofence_alt_m', title: msg('Altura máxima'), words: msg('geocerca techo límite') },
    { id: 'geofence_dist_m', title: msg('Distancia máxima'), words: msg('geocerca radio límite') },
    { id: 'geofence_land', title: msg('Bajar si se sale'), words: msg('geocerca aterrizar') },
    { id: 'batt_land_soc', title: msg('Aterrizar al llegar a'), words: msg('batería baja reserva') },
    { id: 'alert_sound', title: msg('Sonidos de vuelo y avisos'), words: msg('alertas pitidos silencio') },
    { id: 'sound_volume', title: msg('Volumen') },
    { id: 'batteries', title: msg('Baterías'), words: msg('diario ciclos celdas') },
  ],
  zones: [
    {
      id: 'zones_data',
      title: msg('Zonas de vuelo de ENAIRE'),
      words: msg('espacio aéreo, actualizar, restricciones'),
    },
    { id: 'enaire_show', title: msg('Mostrar las zonas en el mapa'), words: msg('espacio aéreo') },
    { id: 'enaire_aero', title: msg('Zonas aeronáuticas') },
    { id: 'enaire_urbano', title: msg('Zonas urbanas') },
    { id: 'enaire_infra', title: msg('Zonas de infraestructuras') },
    { id: 'pilot', title: msg('Tu posición'), words: msg('ubicación, GPS, GNSS') },
    { id: 'weather_enabled', title: msg('Consultar el tiempo'), words: msg('meteorología, viento') },
    { id: 'traffic_enabled', title: msg('Mostrar otros aviones'), words: msg('tráfico, ADS-B') },
  ],
  video: [
    { id: 'hud', title: msg('Datos sobre el vídeo'), words: msg('hud horizonte rumbo') },
    { id: 'video_fill', title: msg('Vídeo a toda la pantalla'), words: msg('recortar franjas') },
    { id: 'fast_render', title: msg('Dibujado rápido'), words: msg('rendimiento batería') },
    { id: 'dual', title: msg('Grabar en pareja'), words: msg('grabación mp4') },
    { id: 'capture_link', title: msg('Registrar el tráfico de red'), words: msg('pcap wireshark') },
    { id: 'csv', title: msg('Telemetría en CSV'), words: msg('exportar datos') },
  ],
  practice: [
    { id: 'quality', title: msg('Calidad del escenario'), words: msg('gráficos gpu rendimiento') },
    { id: 'scene', title: msg('Vídeo de fondo'), words: msg('demo claro escena') },
    { id: 'tilt', title: msg('Inclinación de la cámara'), words: msg('whoop') },
    { id: 'fov', title: msg('Campo de visión'), words: msg('whoop') },
    { id: 'wind', title: msg('Viento') },
  ],
  links: [
    { id: 'panel', title: msg('Panel web'), words: msg('móvil tableta navegador QR Tailscale puerto') },
    { id: 'cloud', title: msg('Copia en la nube'), words: msg('Cometapp Cloud sincronizar cuenta') },
    { id: 'assistant', title: msg('Asistente'), words: msg('IA proveedor clave modelo voz micrófono F12') },
  ],
  stream: [
    { id: 'stream', title: msg('Emisión en directo'), words: msg('RTMP OBS YouTube Twitch directo stream') },
  ],
  system: [
    {
      id: 'performance',
      title: msg('Modo de energía'),
      words: msg('rendimiento batería ahorro velocidad vatios'),
    },
    { id: 'language', title: msg('Idioma'), words: msg('inglés francés alemán') },
    { id: 'ui_zoom', title: msg('Tamaño de la interfaz'), words: msg('zoom letra grande accesibilidad') },
    { id: 'reduced_motion', title: msg('Reducir el movimiento'), words: msg('animaciones accesibilidad') },
    { id: 'check_updates', title: msg('Buscar al abrir Cometa'), words: msg('actualizaciones versión') },
    { id: 'notes', title: msg('Novedades'), words: msg('versión cambios') },
    { id: 'licences', title: msg('Licencias') },
    { id: 'folder', title: msg('Datos de Cometa'), words: msg('carpeta diagnóstico') },
    { id: 'manual', title: msg('Manual de uso'), words: msg('ayuda') },
  ],
  keys: [{ id: 'shortcuts', title: msg('Atajos de teclado'), words: msg('teclas botones') }],
  log: [],
}

export const ENTRIES: (Find & { page: SettingsPage })[] = PAGES.flatMap(({ id }) =>
  FIND[id].map((entry) => ({ ...entry, page: id })),
)

const LIMITS = [
  'gps_takeoff_min',
  'gps_stable_s',
  'no_gps',
  'geofence_alt_m',
  'geofence_dist_m',
  'geofence_land',
]

/** Whether a row is on its page with this link: the pages leave out what it does not obey. */
export function shown(id: string, source: Source, ownRates: boolean) {
  if (ownRates && (id === 'gain' || id === 'expo')) return false
  if (source === 'mavlink') return id !== 'gps_stable_s' && id !== 'no_gps'
  return source !== 'elrs' || !LIMITS.includes(id)
}
