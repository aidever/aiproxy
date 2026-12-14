import '@/assets/styles/index.scss'
import './headless.scss'

import AltRouteOutlinedIcon from '@mui/icons-material/AltRouteOutlined'
import ForkRightOutlinedIcon from '@mui/icons-material/ForkRightOutlined'
import { Alert, Box, Button, createTheme, FormControl, InputLabel, List, MenuItem, Paper, Select, Stack, SvgIcon, ThemeProvider } from '@mui/material'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { useTranslation } from 'react-i18next'
import { BrowserRouter, Navigate, Route, Routes } from 'react-router'
import type { Rule } from 'tauri-plugin-mihomo-api'

import iconDark from '@/assets/image/icon_dark.svg?react'
import iconLight from '@/assets/image/icon_light.svg?react'
import LogoSvg from '@/assets/image/logo.svg?react'
import ProxiesSvg from '@/assets/image/itemicon/proxies.svg?react'
import RulesSvg from '@/assets/image/itemicon/rules.svg?react'
import { LayoutItem } from '@/components/layout/layout-item'
import { defaultDarkTheme, defaultTheme } from '@/pages/_theme'
import { navigationItems } from '@/pages/_navigation-meta'
import RulesPage from '@/pages/rules'
import { RefreshersContext, RulesContext } from '@/providers/app-data-context'
import { localWebApi } from '@/services/headless-transport'
import { initializeLanguage, resolveLanguage } from '@/services/i18n'

// This adapter is only loaded in the headless build. The native entry and
// Specta-generated IPC bindings are kept intact, with no forged Tauri runtime.
Object.defineProperty(window, '__VERGE_HEADLESS__', { value: true })

// Read-only state comes from the same Mihomo model used by the upstream
// AppDataProvider. Keep server control token and runtime YAML out of Web.
function HeadlessRules() {
  const [rules, setRules] = useState<Rule[]>([])
  const [error, setError] = useState(false)
  const refreshRules = useCallback(async () => {
    try {
      const res = await fetch('/api/runtime/rules', { cache: 'no-store' })
      if (!res.ok) throw new Error('Rules unavailable')
      const data = (await res.json()) as { rules: Rule[] }
      setRules(data.rules)
      setError(false)
    } catch {
      setError(true)
    }
  }, [])
  const refreshers = useMemo(() => ({
    refreshRules,
    refreshAll: refreshRules,
    refreshRuleProviders: async () => undefined,
    refreshProxy: async () => undefined,
    refreshClashConfig: async () => undefined,
    refreshSysproxy: async () => undefined,
  }), [refreshRules])
  return (
    <RulesContext value={{ rules, ruleProviders: {} }}>
      <RefreshersContext value={refreshers}>
        {error && <p role="alert">Mihomo rules are unavailable. <button onClick={refreshRules}>Retry</button></p>}
        <RulesPage />
      </RefreshersContext>
    </RulesContext>
  )
}

type Selectors = {
  profileId: string
  revision: string
  groups: { name: string; now: string | null; members: string[] }[]
}

function HeadlessProxies() {
  const { t, i18n } = useTranslation()
  const zh = i18n.language.startsWith('zh')
  const [value, setValue] = useState<Selectors>()
  const [working, setWorking] = useState(false)
  const [problem, setProblem] = useState(false)
  const reload = useCallback(async () => {
    setWorking(true)
    try {
      setValue(await localWebApi<Selectors>('/api/runtime/selectors'))
      setProblem(false)
    } catch {
      setProblem(true)
    } finally {
      setWorking(false)
    }
  }, [])
  useEffect(() => { void reload() }, [reload])
  async function select(group: string, node: string) {
    if (!value || working) return
    setWorking(true)
    try {
      await localWebApi('/api/runtime/selectors/select', {
        profileId: value.profileId, revision: value.revision, group, node,
      })
      await reload()
    } catch {
      setProblem(true)
    } finally {
      setWorking(false)
    }
  }
  return <Box sx={{ height: '100%', overflow: 'auto', p: 2 }}>
    <Stack direction="row" sx={{ alignItems: "center", justifyContent: "space-between" }}>
      <h2>{t(navigationItems.proxies.label)}</h2>
      <Button disabled={working} onClick={reload}>{zh ? '刷新' : 'Refresh'}</Button>
    </Stack>
    {problem && <Alert severity="error">{zh ? '无法确认代理节点，请刷新后重试。' : 'The proxy selection could not be confirmed. Refresh and try again.'}</Alert>}
    <Stack sx={{ gap: 2 }} aria-busy={working}>
      {value?.groups.length === 0 && <Alert severity="info">{zh ? '当前配置没有可手动切换的代理组。' : 'This profile has no manually selectable proxy groups.'}</Alert>}
      {value?.groups.map((group, index) => <FormControl fullWidth key={group.name} disabled={working}>
        <InputLabel id={`selector-${index}`}>{group.name}</InputLabel>
        <Select labelId={`selector-${index}`} label={group.name}
          value={group.now ?? ''} onChange={(event) => void select(group.name, event.target.value)}>
          {group.members.map((node) => <MenuItem key={node} value={node}>{node}</MenuItem>)}
        </Select>
      </FormControl>)}
    </Stack>
  </Box>
}

function HeadlessLayout() {
  const { t } = useTranslation()
  const [dark, setDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches)
  const theme = useMemo(() => createTheme({
    palette: { mode: dark ? 'dark' : 'light', primary: { main: (dark ? defaultDarkTheme : defaultTheme).primary_color } },
  }), [dark])
  useEffect(() => {
    const scheme = matchMedia('(prefers-color-scheme: dark)')
    const change = (event: MediaQueryListEvent) => setDark(event.matches)
    scheme.addEventListener('change', change)
    return () => scheme.removeEventListener('change', change)
  }, [])
  const rules = navigationItems.rules
  return (
    <ThemeProvider theme={theme}>
      <BrowserRouter>
        <Paper square elevation={0} className="linux layout verge-headless" sx={{ width: '100vw', height: '100dvh' }}>
          <div className="layout-content">
            <div className="layout-content__left">
              <div className="the-logo">
                <div style={{ display: 'flex', height: 27, justifyContent: 'space-between' }}>
                  <SvgIcon component={dark ? iconDark : iconLight} inheritViewBox
                    sx={{ width: 36, height: 36, mt: '-3px', mr: '5px', ml: '-3px' }} />
                  <LogoSvg fill={dark ? 'white' : 'black'} />
                </div>
              </div>
              <List className="the-menu">
                <LayoutItem to={navigationItems.proxies.path} icon={[<AltRouteOutlinedIcon key="mui" />, <ProxiesSvg key="svg" />]}>
                  {t(navigationItems.proxies.label)}
                </LayoutItem>
                <LayoutItem to={rules.path} icon={[<ForkRightOutlinedIcon key="mui" />, <RulesSvg key="svg" />]}>
                  {t(rules.label)}
                </LayoutItem>
              </List>
            </div>
            <div className="layout-content__right">
              <div className="the-bar" />
              <div className="the-content">
                <Routes>
                  <Route path="/proxies" element={<HeadlessProxies />} />
                  <Route path="/rules" element={<HeadlessRules />} />
                  <Route path="*" element={<Navigate to="/rules" replace />} />
                </Routes>
              </div>
            </div>
          </div>
        </Paper>
      </BrowserRouter>
    </ThemeProvider>
  )
}

initializeLanguage(resolveLanguage(navigator.language)).finally(() => {
  const container = document.getElementById('root')
  if (!container) throw new Error('Missing application root')
  createRoot(container).render(<HeadlessLayout />)
  document.getElementById('initial-loading-overlay')?.remove()
})
