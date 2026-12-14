import type { CheckOptions, Update } from '@tauri-apps/plugin-updater'

// Build capability, never a preference, profile field, or remote toggle. Enable
// only together with a verified Jing signing key, endpoints and native plugin.
export const hasSignedAppUpdates: boolean = false

export const checkForUpdate = async (
  options?: CheckOptions,
): Promise<Update | null> => {
  if (!hasSignedAppUpdates) throw new Error('Jing has no signed update channel')
  const { check } = await import('@tauri-apps/plugin-updater')
  return check(options ?? {})
}
