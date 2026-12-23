import { slice, useSlice } from '../bridge/client'
import { Note, Section } from '../kit/layout'
import { t } from '../lib/t'
import { Cap } from './parts'
import { PRINTED, SHORTCUTS } from './shortcuts'

export default function Keys() {
  const elrs = useSlice('flight_setup')?.elrs
  const mac = slice('view').value.os === 'mac'
  return (
    <div id="shortcuts" class="max-w-190">
      {elrs && (
        <div class="pt-6">
          <Note title={t('Con ELRS')}>
            {t(
              'L deja el gas al mínimo; para volver a regularlo, centra las palancas y pulsa Iniciar subida.',
            )}
          </Note>
        </div>
      )}
      {SHORTCUTS.map((group) => (
        <Section key={group.when} title={t(group.when)}>
          <ul>
            {group.rows.map((row) => (
              <li key={row.does} class="flex min-h-12 items-center gap-4 border-line border-b py-1.5">
                <span class="flex w-40 shrink-0 flex-wrap gap-1 tight:w-36">
                  {row.keys.map((key) => (
                    <Cap key={key}>{PRINTED[key] ? t(PRINTED[key]) : key}</Cap>
                  ))}
                </span>
                <span class="min-w-0 flex-1">{t(row.does)}</span>
                {row.pad && (
                  <span class="flex shrink-0 items-center gap-2 text-paper-3 text-sm">
                    <span class="tight:sr-only">{t('Mando')}</span>
                    <Cap>{row.pad === 'Vista' || row.pad === 'Menú' ? t(row.pad) : row.pad}</Cap>
                  </span>
                )}
              </li>
            ))}
          </ul>
          {group.note && <p class="pt-3 text-paper-3 text-sm">{t(group.note)}</p>}
        </Section>
      ))}
      {mac && (
        <p class="pt-4 text-paper-3 text-sm">
          {t('En un Mac puede que las teclas F pidan mantener la tecla fn.')}
        </p>
      )}
    </div>
  )
}
