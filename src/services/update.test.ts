import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { expect, it, vi } from 'vitest'

import { SystemInfoCard } from '@/components/home/system-info-card'
import { UpdateButton } from '@/components/layout/update-button'
import { searchSettings } from '@/components/setting/settings-catalog'
import { checkForUpdate, hasSignedAppUpdates } from '@/services/update'

const { nativeCheck, queries } = vi.hoisted(() => ({
  nativeCheck: vi.fn(),
  queries: vi.fn(({ queryKey }: { queryKey: string[] }) => ({
    data:
      queryKey[0] === 'getSystemInfo' ? 'Jing fixture OS' : { available: true },
  })),
}))

vi.mock('@mui/material', () => ({
  Button: 'button',
  Chip: 'span',
  Stack: 'div',
  Typography: 'span',
  Divider: 'hr',
  IconButton: 'button',
}))
vi.mock('@mui/icons-material', () => ({
  InfoOutlined: 'i',
  SettingsOutlined: 'i',
  PauseCircleOutlined: 'i',
  AdminPanelSettingsOutlined: 'i',
  DnsOutlined: 'i',
  ExtensionOutlined: 'i',
}))
vi.mock('react-router', () => ({ useNavigate: () => vi.fn() }))
vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (s: string) => s }),
}))
vi.mock('ahooks', () => ({ useLockFn: (fn: unknown) => fn }))
vi.mock('@/components/home/enhanced-card', () => ({ EnhancedCard: 'section' }))
vi.mock('@/hooks/use-service-installer', () => ({
  useServiceInstaller: () => ({}),
}))
vi.mock('@/hooks/use-system-state', () => ({
  useSystemState: () => ({ runningMode: 'NotRunning' }),
}))
vi.mock('@/services/cmds', () => ({ getSystemInfo: vi.fn() }))
vi.mock('@/services/notice-service', () => ({ showNotice: {} }))
vi.mock('@tauri-apps/plugin-updater', () => ({ check: nativeCheck }))
vi.mock('@/hooks/use-verge', () => ({
  useVerge: () => ({ verge: { auto_check_update: true } }),
}))
vi.mock('@/services/query-client', () => ({ useQuery: queries }))
vi.mock('@/components/setting/mods/update-viewer', () => ({
  UpdateViewer: () => null,
}))

it('disables the app update channel independently of old preferences and cached results', async () => {
  expect(hasSignedAppUpdates).toBe(false)
  await expect(checkForUpdate()).rejects.toThrow('no signed update channel')
  expect(renderToStaticMarkup(createElement(UpdateButton))).toBe('')
  expect(queries).toHaveBeenCalledWith(
    expect.objectContaining({ queryKey: ['checkUpdate'], enabled: false }),
  )
  expect(nativeCheck).not.toHaveBeenCalled()
})

it('keeps the OS and version visible without offering a manual update check', () => {
  const html = renderToStaticMarkup(createElement(SystemInfoCard))
  expect(html).toContain('Jing fixture OS')
  expect(html).toContain('home.components.systemInfo.fields.vergeVersion')
  expect(html).not.toContain(
    'home.components.systemInfo.fields.lastCheckUpdate',
  )
})

it('does not advertise missing actions in the settings search', () => {
  const identity = (s: string) => s
  for (const os of ['windows', 'macos', 'linux']) {
    const results = searchSettings('update', os, identity, identity).map(
      (entry) => entry.name,
    )
    expect(results).not.toContain(
      'settings.components.verge.advanced.fields.checkUpdates',
    )
    expect(results).not.toContain('settings.modals.misc.fields.autoCheckUpdate')
    expect(results).toContain(
      'settings.sections.clash.form.fields.updateGeoData',
    )
  }
})
