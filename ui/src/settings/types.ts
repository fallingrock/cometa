/** Settings any page may change by its key. Their rules and limits live in the core. */
export interface Values {
  gain: number
  expo: number
  deadzone: number
  hover_throttle: number
  mode: number
  invert_throttle: boolean
  invert_yaw: boolean
  invert_pitch: boolean
  invert_roll: boolean
  batt_land_soc: number
  geofence_alt_m: number
  geofence_dist_m: number
  geofence_land: boolean
  gps_takeoff_min: number
  gps_stable_s: number
  alert_sound: boolean
  sound_volume: number
  hud: boolean
  video_fill: boolean
  fast_render: boolean
  capture_link: boolean
  reduced_motion: boolean
  ui_zoom: number
  check_updates: boolean
  detect_conf: number
  detect_mode: 'Surveillance' | 'Census' | 'Fire'
  detect_sound: boolean
  detect_vibration: boolean
  enaire_show: boolean
  enaire_aero: boolean
  enaire_urbano: boolean
  enaire_infra: boolean
  weather_enabled: boolean
  weather_block_takeoff: boolean
  traffic_enabled: boolean
}

/** The numbers with a ruler: lowest, highest and step. */
export type Measured =
  | 'gain'
  | 'expo'
  | 'deadzone'
  | 'hover_throttle'
  | 'batt_land_soc'
  | 'geofence_alt_m'
  | 'geofence_dist_m'
  | 'gps_takeoff_min'
  | 'gps_stable_s'
  | 'detect_conf'
  | 'sound_volume'
  | 'ui_zoom'

/** One entry of the search of Settings: the `id` of its row, its name and other words for it. */
export interface Find {
  id: string
  title: string
  words?: string
}

declare module '../bridge/types' {
  interface Slices {
    settings: { values: Values; limits: Record<Measured, [number, number, number]> }
  }
}
