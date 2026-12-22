/**
 * What a key does to the curtain, only while the curtain has the focus: the
 * same keys move the map when the map has it.
 */
export function curtainKey(key: string, shift: boolean): Record<string, unknown> | null {
  if (key === 'ArrowLeft' || key === 'ArrowRight')
    return { step: key === 'ArrowLeft' ? -1 : 1, coarse: shift }
  return { Enter: { to: 50 }, Home: { to: 5 }, End: { to: 95 } }[key] ?? null
}
