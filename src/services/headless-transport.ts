// The server validates the loopback Host and exact same-origin policy. This flag
// only controls the browser UI; it is not an authorization boundary.
export const isHeadlessWeb = () =>
  typeof window !== 'undefined' &&
  (window as Window & { __VERGE_HEADLESS__?: boolean }).__VERGE_HEADLESS__ === true

export async function localWebApi<T>(path: string, body?: unknown): Promise<T> {
  const response = await fetch(path, body === undefined ? {
    cache: 'no-store',
  } : {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  })
  if (!response.ok) {
    const data = await response.json().catch(() => undefined) as { message?: string } | undefined
    throw new Error(data?.message ?? 'The local Clash service rejected the request')
  }
  return response.json() as Promise<T>
}
