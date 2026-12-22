import { useState } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import { Button, Choices, Switch } from '../kit/controls'
import { Row } from '../kit/layout'
import { Popover } from '../kit/overlay'
import { cx } from '../lib/format'
import { t } from '../lib/t'
import type { Base } from '../map/style'
import { look } from './mode'

/** What the ground looks like: its picture, its shadows and its height. */
export function Layers() {
  const has = useSlice('basemap')
  const [open, setOpen] = useState(false)
  const { base, relief, raised } = look.value
  const names: Record<Base, string> = {
    streets: t('Mapa'),
    aerial: t('Foto aérea'),
    topo: t('Topográfico'),
    forest: t('Vegetación'),
  }
  const bases = (Object.keys(names) as Base[]).filter((one) => one === 'streets' || has?.[one])
  return (
    <>
      <div class="relative">
        <Button icon="layers" label={t('Capas')} pressed={open} onClick={() => setOpen(!open)} />
        {open && (
          <Popover onClose={() => setOpen(false)} label={t('Capas')} class="top-0 right-13 w-72 px-5 py-3">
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
          </Popover>
        )}
      </div>
      <Button
        label={t('Ver en 3D')}
        pressed={!!raised}
        onClick={() => {
          look.value = { ...look.value, raised: !raised }
        }}
      >
        <span class="-mx-4.5">3D</span>
      </Button>
    </>
  )
}
