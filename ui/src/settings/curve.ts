/** The height of a sampled curve at `x`, from −1 to 1. */
export function at(curve: number[], x: number): number {
  const place = ((Math.min(1, Math.max(-1, x)) + 1) / 2) * (curve.length - 1)
  const i = Math.min(curve.length - 2, Math.floor(place))
  const [from = 0, to = 0] = [curve[i], curve[i + 1]]
  return from + (to - from) * (place - i)
}
