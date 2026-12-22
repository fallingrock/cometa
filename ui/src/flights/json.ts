import { useEffect, useState } from 'preact/hooks'

/** What the core lends at `address`. A reply that arrives after a newer address is dropped. */
export function useJson<T>(address: string | null | undefined): T | undefined {
  const [got, setGot] = useState<T>()
  useEffect(() => {
    if (!address) return
    const gone = new AbortController()
    fetch(address, { signal: gone.signal })
      .then((answer) => (answer.ok ? answer.json() : undefined))
      .then((value) => value !== undefined && setGot(() => value as T))
      .catch(() => {})
    return () => gone.abort()
  }, [address])
  return got
}
