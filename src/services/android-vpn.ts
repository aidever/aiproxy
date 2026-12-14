import { invoke } from '@tauri-apps/api/core'

export interface AndroidVpnStatus {
  state: 'idle' | 'starting' | 'running' | 'stopping' | 'cancelled' | 'error'
  profile: 'direct' | 'local'
  error?: string
}

export const androidVpn = {
  status: () => invoke<AndroidVpnStatus>('android_vpn_status'),
  start: () => invoke<AndroidVpnStatus>('android_vpn_start'),
  stop: () => invoke<AndroidVpnStatus>('android_vpn_stop'),
  importProfile: (yaml: string) =>
    invoke<AndroidVpnStatus>('android_vpn_import', { request: { yaml } }),
  resetProfile: () => invoke<AndroidVpnStatus>('android_vpn_reset'),
}
