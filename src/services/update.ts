import type { CheckOptions, Update } from '@tauri-apps/plugin-updater'

// Jing has no signed channel yet. Never offer the upstream app as an upgrade.
export const checkForUpdate = async (
  _options?: CheckOptions,
): Promise<Update | null> => {
  return null
}
