import { setSlice } from '../bridge/client'
import type { Slices } from '../bridge/types'

/** What this page would receive from the core. */
export const slices = {
  settings: {
    values: {
      gain: 0.6,
      expo: 0.2,
      deadzone: 0.08,
      hover_throttle: 0.35,
      mode: 2,
      invert_throttle: false,
      invert_yaw: false,
      invert_pitch: false,
      invert_roll: false,
      batt_land_soc: 12,
      geofence_alt_m: 60,
      geofence_dist_m: 60,
      geofence_land: false,
      gps_takeoff_min: 12,
      gps_stable_s: 10,
      alert_sound: true,
      sound_volume: 0.7,
      hud: true,
      video_fill: false,
      fast_render: false,
      capture_link: false,
      reduced_motion: false,
      ui_zoom: 1,
      check_updates: true,
      detect_conf: 0.25,
      detect_mode: 'Surveillance',
      detect_sound: true,
      detect_vibration: true,
      enaire_show: true,
      enaire_aero: true,
      enaire_urbano: true,
      enaire_infra: true,
      weather_enabled: false,
      weather_block_takeoff: false,
      traffic_enabled: false,
    },
    limits: {
      gain: [0.1, 1, 0.05],
      expo: [0, 0.6, 0.05],
      deadzone: [0.03, 0.25, 0.01],
      hover_throttle: [0.15, 0.7, 0.01],
      batt_land_soc: [5, 40, 1],
      geofence_alt_m: [10, 120, 5],
      geofence_dist_m: [10, 200, 5],
      gps_takeoff_min: [0, 20, 1],
      gps_stable_s: [0, 120, 5],
      detect_conf: [0.05, 0.95, 0.05],
      sound_volume: [0, 1, 0.05],
      ui_zoom: [1, 2, 0.1],
    },
  },
} satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(name: string, args: Record<string, unknown>): unknown {
  if (name !== 'settings.set') return undefined
  const { values } = slices.settings
  slices.settings = { ...slices.settings, values: { ...values, [args.key as string]: args.value } }
  setSlice('settings', slices.settings)
  return null
}
