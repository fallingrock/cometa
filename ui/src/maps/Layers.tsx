import { useState } from 'preact/hooks'
import { ask, useSlice } from '../bridge/client'
import { Button, Choices, Switch } from '../kit/controls'
import { Row } from '../kit/layout'
import { Popover } from '../kit/overlay'
import { cx } from '../lib/format'
import { msg, t } from '../lib/t'
import type { Base } from '../map/style'
import { look } from './mode'
import { KINDS } from './Sky'
import './types'

const KIND_NAMES = [msg('Con autorización'), msg('Con condiciones'), msg('Prohibida'), msg('Otras')]

/** What the ground looks like and what is drawn over it. */
export function Layers() {
  const has = useSlice('basemap')
  const airspace = useSlice('airspace')
  const settings = useSlice('settings')?.values
  const [open, setOpen] = useState(false)
  const { base, relief, raised } = look.value
  const names: Record<Base, string> = {
    streets: t('Mapa'),
    aerial: t('Foto aérea'),
    topo: t('Topográfico'),
    forest: t('Vegetación'),
  }
  const bases = (Object.keys(names) as Base[]).filter((one) => one === 'streets' || has?.[one])
  const set = (key: string, value: boolean) => ask('settings.set', { key, value })
  const zones = airspace?.zones
  const simulated = !!airspace?.traffic.demo
  return (
    <>
      <div class="relative">
        <Button icon="layers" label={t('Capas')} pressed={open} onClick={() => setOpen(!open)} />
        {open && (
          <Popover
            onClose={() => setOpen(false)}
            label={t('Capas')}
            class="top-0 right-13 max-h-[calc(100vh-200px)] w-72 overflow-y-auto px-5 py-3"
          >
            <Choices
              label={t('Fondo')}
              value={base}
              options={bases}
              onChange={(next) => {
                look.value = { ...look.value, base: next }
              }}
              each={(_, here) =>
                cx('flex h-11 items-center gap-3 font-medium', !here && 'text-paper-2 hover:text-paper')
              }
            >
              {(one, here) => (
                <>
                  <span
                    class={cx('size-3 rotate-45 border-2', here ? 'border-flare bg-flare' : 'border-line-2')}
                  />
                  {names[one]}
                </>
              )}
            </Choices>
            <Row title={t('Relieve')}>
              <Switch
                label={t('Relieve')}
                on={!!relief}
                onChange={(on) => {
                  look.value = { ...look.value, relief: on }
                }}
              />
            </Row>
            <Row
              title={t('Zonas de ENAIRE')}
              detail={zones && !zones.data && !zones.loading ? t('Sin datos descargados') : undefined}
            >
              <Switch
                label={t('Zonas de ENAIRE')}
                on={!!zones?.data && !!settings?.enaire_show}
                disabled={!zones?.data}
                onChange={(on) => set('enaire_show', on)}
              />
            </Row>
            {settings?.enaire_show && zones?.data && (
              <ul class="grid grid-cols-2 gap-x-3 gap-y-1 border-line border-b py-2.5 text-paper-2 text-sm">
                {KINDS.map((kind, i) => (
                  <li key={kind.colour} class="flex items-center gap-2">
                    <span
                      class={cx('h-0 w-5 shrink-0 border-t-2', i !== 2 && 'border-dashed')}
                      style={{ borderColor: kind.colour }}
                    />
                    {t(KIND_NAMES[i] ?? '')}
                  </li>
                ))}
              </ul>
            )}
            <Row title={t('Tráfico aéreo')} detail={simulated ? t('Aviones simulados, sin red') : undefined}>
              <Switch
                label={t('Tráfico aéreo')}
                on={simulated || !!settings?.traffic_enabled}
                disabled={simulated}
                onChange={(on) => set('traffic_enabled', on)}
              />
            </Row>
          </Popover>
        )}
      </div>
      <Button
        label={t('Ver en 3D')}
        pressed={!!raised}
        // The plate alone hardly tells: the edge turns white too.
        style={raised ? { '--edge': 'var(--color-paper)' } : undefined}
        onClick={() => {
          look.value = { ...look.value, raised: !raised }
        }}
      >
        <span class="-mx-4.5">3D</span>
      </Button>
    </>
  )
}
