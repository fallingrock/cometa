import { ICONS, type IconName } from './icons'

export type { IconName }

/** Decorative: the control that holds it carries the name. */
export function Icon({ name, size = 20, class: cls }: { name: IconName; size?: number; class?: string }) {
  return (
    <svg
      class={`shrink-0 ${cls ?? ''}`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width={size >= 28 ? 1.5 : 1.75}
      stroke-linecap="square"
      stroke-linejoin="miter"
      aria-hidden="true"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: constant shapes from icons.ts
      dangerouslySetInnerHTML={{ __html: ICONS[name] }}
    />
  )
}

/** The kite of the logo. */
export function Mark({ size = 24, class: cls }: { size?: number; class?: string }) {
  return (
    <svg class={cls} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d="M12 1.5 22.5 12 12 22.5 1.5 12Z" fill="var(--color-flare)" />
      <path d="M12 7.5 16.5 12 12 16.5 7.5 12Z" fill="#000" />
    </svg>
  )
}
