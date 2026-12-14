import { invoke } from '@tauri-apps/api/core'
import type { Rule } from 'tauri-plugin-mihomo-api'

export interface AndroidVpnStatus {
  state: 'idle' | 'starting' | 'running' | 'stopping' | 'cancelled' | 'error'
  profile: 'direct' | 'local'
  error?: string
}

export interface AndroidProxyGroup {
  name: string
  type: string
  now: string
  selectable: boolean
  members: string[]
}

export interface AndroidProfile {
  id: string
  name: string
  remote: boolean
}
export interface AndroidProfiles {
  active?: string
  profiles: AndroidProfile[]
}

export const androidVpn = {
  status: () => invoke<AndroidVpnStatus>('android_vpn_status'),
  start: () => invoke<AndroidVpnStatus>('android_vpn_start'),
  stop: () => invoke<AndroidVpnStatus>('android_vpn_stop'),
  profiles: () => invoke<AndroidProfiles>('android_vpn_profiles'),
  importProfile: (name: string, yaml: string) =>
    invoke<AndroidProfiles>('android_vpn_import', { request: { name, yaml } }),
  subscribe: (url: string) =>
    invoke<AndroidProfiles>('android_vpn_subscribe', { url }),
  refreshSubscription: (id: string) =>
    invoke<AndroidProfiles>('android_vpn_refresh_subscription', { id }),
  activate: (id: string | null) =>
    invoke<AndroidProfiles>('android_vpn_activate', { id }),
  remove: (id: string) => invoke<AndroidProfiles>('android_vpn_remove', { id }),
  rules: () => invoke<{ rules: Rule[] }>('android_vpn_rules'),
  groups: () => invoke<{ groups: AndroidProxyGroup[] }>('android_vpn_groups'),
  select: (group: string, member: string) =>
    invoke<AndroidVpnStatus>('android_vpn_select', {
      request: { group, member },
    }),
}
