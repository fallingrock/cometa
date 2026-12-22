export type MarkKind = 'drone' | 'pilot' | 'home' | 'last' | 'traffic'

/** How each thing looks on every map of the app, centred on 0,0 and facing north. */
export function MarkShape({ kind }: { kind: MarkKind }) {
  if (kind === 'drone' || kind === 'traffic')
    return (
      <path
        d="M0-10 7 7 0 3-7 7z"
        transform={kind === 'traffic' ? 'scale(0.8)' : undefined}
        fill={kind === 'drone' ? 'var(--color-paper)' : 'var(--color-amber)'}
        stroke="#000"
        stroke-width="1.2"
      />
    )
  if (kind === 'last')
    return (
      <>
        <path d="M-6-6 6 6M6-6-6 6" stroke="#000" stroke-width="6" />
        <path d="M-5-5 5 5M5-5-5 5" stroke="var(--color-paper)" stroke-width="2.5" />
      </>
    )
  return (
    <circle
      r={kind === 'home' ? 4.5 : 3.5}
      fill={kind === 'home' ? 'var(--color-paper)' : 'var(--color-ice)'}
      stroke="#000"
      stroke-width="1.5"
    />
  )
}
