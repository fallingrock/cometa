/** The longest round distance that fits in `room` pixels. */
export function scaleBar(metresPerPixel: number, room: number): { metres: number; width: number } {
  const most = metresPerPixel * room
  const ten = 10 ** Math.floor(Math.log10(most))
  const metres = ten * (most >= 5 * ten ? 5 : most >= 2 * ten ? 2 : 1)
  return { metres, width: metres / metresPerPixel }
}
