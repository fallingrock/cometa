import type { ComponentChildren } from 'preact'
import { ask, useSlice } from '../bridge/client'
import type { Tone } from '../bridge/types'
import { type Option, Segmented, Slider, Switch } from '../kit/controls'
import { Row } from '../kit/layout'
import type { Measured, Values } from './types'

/** Rows bound to one setting of the core, by its key: `<Toggle of="geofence_land" … />`. */
type Of<Kind> = { [K in keyof Values]: Values[K] extends Kind ? K : never }[keyof Values]

interface Shown<K> {
  of: K
  title: string
  detail?: ComponentChildren
  tone?: Tone
  disabled?: boolean
}

const set = (key: keyof Values, value: unknown) => ask('settings.set', { key, value })

export function Toggle({ of, title, detail, tone, disabled }: Shown<Of<boolean>>) {
  const settings = useSlice('settings')
  return (
    <Row id={of} title={title} detail={detail} tone={tone}>
      {settings && (
        <Switch label={title} on={settings.values[of]} disabled={disabled} onChange={(on) => set(of, on)} />
      )}
    </Row>
  )
}

export function Amount({
  of,
  title,
  detail,
  tone,
  disabled,
  format,
}: Shown<Measured> & { format: (value: number) => string }) {
  const settings = useSlice('settings')
  const [min, max, step] = settings?.limits[of] ?? [0, 1, 1]
  return (
    <Row id={of} title={title} detail={detail} tone={tone} wide>
      {settings && (
        <Slider
          label={title}
          value={settings.values[of]}
          min={min}
          max={max}
          step={step}
          format={format}
          disabled={disabled}
          onChange={(value) => set(of, value)}
        />
      )}
    </Row>
  )
}

/** One of a few words. */
export function Choice<K extends 'detect_mode' | 'performance'>({
  of,
  title,
  detail,
  tone,
  options,
}: Shown<K> & { options: Option<Values[K]>[] }) {
  const settings = useSlice('settings')
  return (
    <Row id={of} title={title} detail={detail} tone={tone}>
      {settings && (
        <Segmented
          label={title}
          value={settings.values[of]}
          options={options}
          onChange={(value) => set(of, value)}
        />
      )}
    </Row>
  )
}
