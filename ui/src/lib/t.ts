import { signal } from '@preact/signals'

export const LANGUAGES = {
  es: 'Español',
  en: 'English',
  fr: 'Français',
  de: 'Deutsch',
  ru: 'Русский',
  ca: 'Català',
  zh: '简体中文',
} as const
export type Lang = keyof typeof LANGUAGES

export const lang = signal<Lang>('es')
const catalog = signal<Record<string, string>>({})

/**
 * Spanish is the key: `t('Batería al ~ %', 18)`. Each `~` takes the next
 * argument. The catalogs are the ones in crates/cometa/assets/i18n.
 */
export function t(text: string, ...args: (string | number)[]): string {
  const found = catalog.value[text] ?? text
  let next = 0
  return args.length ? found.replace(/~/g, () => String(args[next++] ?? '~')) : found
}

/** A text that waits in a table and goes through `t` when it is drawn. `test/texts.test.ts` checks both. */
export const msg = (text: string) => text

export async function setLanguage(next: Lang) {
  if (next !== 'es') {
    const answer = await fetch(`i18n/${next}.json`)
    catalog.value = answer.ok ? await answer.json() : {}
  } else {
    catalog.value = {}
  }
  lang.value = next
  document.documentElement.lang = next
}
