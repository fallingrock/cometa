import { useState } from 'preact/hooks'
import { ask, slice } from '../bridge/client'
import { t } from '../lib/t'
import { Button } from './controls'
import { Icon, type IconName } from './Icon'
import { Popover } from './overlay'

function Way({ icon, onClick, children }: { icon: IconName; onClick: () => void; children: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      class="flex h-12 w-full items-center gap-3.5 px-4 text-left font-medium hover:bg-plate-2 active:bg-plate-3"
    >
      <Icon name={icon} class="text-paper-2" />
      {children}
    </button>
  )
}

/**
 * The way out of a full screen, which has no frame to close. On Windows Cometa
 * opens like that, often on a computer without a keyboard.
 */
export function Leave() {
  const [open, setOpen] = useState(false)
  if (!slice('view').value.fullscreen) return null
  return (
    <div class="relative shrink-0">
      <Button icon="power" label={t('Salir')} pressed={open} onClick={() => setOpen(!open)} />
      {open && (
        <Popover onClose={() => setOpen(false)} label={t('Salir')} class="top-13 right-0 w-max py-1.5">
          <Way icon="minimize" onClick={() => ask('fullscreen', { on: false })}>
            {t('Salir de la pantalla completa (F11)')}
          </Way>
          <Way
            icon="power"
            onClick={() => {
              setOpen(false)
              ask('quit')
            }}
          >
            {t('Salir de Cometa')}
          </Way>
        </Popover>
      )}
    </div>
  )
}
