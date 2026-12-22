import './app.css'
import { render } from 'preact'
import { App } from './app'
import { connect, slice } from './bridge/client'
import { startKeyboard } from './bridge/keys'
import { setLanguage } from './lib/t'

const root = document.getElementById('app') as HTMLElement

// `pnpm dev` with `?mock=…` draws a screen without the core, and `?mock&page=kit` the shared pieces.
const query = new URLSearchParams(location.search)
if (import.meta.env.DEV && query.has('mock')) await import('./mock')
else await connect()
const Root = import.meta.env.DEV && query.get('page') === 'kit' ? (await import('./mock/Kit')).default : App

await setLanguage(slice('view').value.lang)
slice('view').subscribe(({ lang }) => void (lang !== document.documentElement.lang && setLanguage(lang)))
startKeyboard()
render(<Root />, root)
