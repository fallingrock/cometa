import './app.css'
import { render } from 'preact'
import { App } from './app'
import { connect, slice } from './bridge/client'
import { startKeyboard } from './bridge/keys'
import { setLanguage } from './lib/t'

const root = document.getElementById('app') as HTMLElement

// `pnpm dev?mock=…` draws a screen without the core.
if (import.meta.env.DEV && new URLSearchParams(location.search).has('mock')) await import('./mock')
else await connect()

await setLanguage(slice('view').value.lang)
slice('view').subscribe(({ lang }) => void (lang !== document.documentElement.lang && setLanguage(lang)))
startKeyboard()
render(<App />, root)
