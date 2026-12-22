import type { ComponentType } from 'preact'
import { useEffect, useState } from 'preact/hooks'
import { linked, slice } from './bridge/client'
import type { Page } from './bridge/types'
import { AlertLane, FlightConfirm } from './cockpit/Alerts'
import { Cockpit } from './cockpit/Cockpit'
import { Icon } from './kit/Icon'
import { t } from './lib/t'
import { Sidebar } from './sidebar'

/** Every page loads when it is first opened. */
const PAGES: Record<Page, () => Promise<{ default: ComponentType }>> = {
  connect: () => import('./connect/Connect'),
  maps: () => import('./maps/Maps'),
  flights: () => import('./flights/Flights'),
  vision: () => import('./vision/Vision'),
  autopilot: () => import('./autopilot/Autopilot'),
  assistant: () => import('./assistant/Assistant'),
  settings: () => import('./settings/Settings'),
}

function Body({ page }: { page: Page }) {
  const [shown, setShown] = useState<{ page: Page; Screen: ComponentType }>()
  useEffect(() => {
    let current = true
    PAGES[page]().then((found) => current && setShown({ page, Screen: found.default }))
    return () => {
      current = false
    }
  }, [page])
  // The previous page stays until the next one is ready: bundles are local, so it is one frame.
  return shown ? <shown.Screen key={shown.page} /> : <main class="flex-1" />
}

/** The core stopped answering. The aircraft follows its own failsafe; the page must not look alive. */
function LinkLost() {
  return (
    <div role="alert" class="fixed inset-0 z-50 flex items-center justify-center gap-4 bg-night/90">
      <Icon name="loader-circle" class="animate-spin" />
      <p class="font-medium">{t('Cometa no responde. Reconectando…')}</p>
    </div>
  )
}

export function App() {
  const { page, still } = slice('view').value
  const confirm = slice('confirm').value
  useEffect(() => {
    const root = document.documentElement
    root.dataset.layer = confirm ? 'dialog' : page ? 'page' : 'cockpit'
    root.classList.toggle('still', still)
  }, [page, still, confirm])
  return (
    <>
      {page ? (
        <div class="flex h-full">
          <Sidebar page={page} />
          <Body page={page} />
          <AlertLane class="right-4 bottom-4 max-w-120 justify-items-end!" />
        </div>
      ) : (
        <Cockpit />
      )}
      <FlightConfirm />
      {!linked.value && <LinkLost />}
    </>
  )
}
