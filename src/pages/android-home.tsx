import AltRouteRounded from '@mui/icons-material/AltRouteRounded'
import HomeRounded from '@mui/icons-material/HomeRounded'
import RuleRounded from '@mui/icons-material/RuleRounded'
import SettingsEthernetRounded from '@mui/icons-material/SettingsEthernetRounded'
import ShieldOutlined from '@mui/icons-material/ShieldOutlined'
import {
  Alert,
  Box,
  BottomNavigation,
  BottomNavigationAction,
  MenuItem,
  TextField,
  Button,
  Chip,
  CssBaseline,
  Stack,
  Typography,
  useMediaQuery,
} from '@mui/material'
import { createTheme, ThemeProvider } from '@mui/material/styles'
import { useMemo, useState } from 'react'
import useSWR from 'swr'

import { BasePage } from '@/components/base/base-page'
import { EnhancedCard } from '@/components/home/enhanced-card'
import { RuleAssistantSurface } from '@/components/rule/rule-assistant'
import { androidVpn, type AndroidVpnStatus } from '@/services/android-vpn'
import { mutate as runIntent } from '@/services/mutate'

import { useLoadingOverlay } from './_layout/hooks/use-loading-overlay'
import { defaultDarkTheme, defaultTheme } from './_theme'
import AndroidProfilesPage from './android-profiles'
import { RulesList } from './rules'

const labels = {
  en: {
    home: 'Home',
    rules: 'Rules',
    proxies: 'Proxies',
    startBefore: 'Start the VPN to view the active configuration.',
    none: 'No groups in this profile.',
    connection: 'VPN connection',
    profile: 'Profiles',
    manage: 'Manage profiles',
    idle: 'Not connected',
    starting: 'Starting',
    running: 'Connected',
    stopping: 'Stopping',
    cancelled: 'Permission was not granted',
    error: 'Unable to connect',
    start: 'Start VPN',
    stop: 'Stop VPN',
    direct: 'Built-in direct rules',
    local: 'Local Mihomo profile',
    import: 'Import YAML',
    reset: 'Use built-in direct rules',
    hint: 'The built-in profile routes traffic directly. Import a trusted Mihomo YAML file to use your own rules.',
    limits:
      'Stop the VPN before changing profiles. Imported profiles stay on this device.',
    engineFailure:
      'Mihomo could not start. Check your Android VPN permission and profile.',
    badProfile: 'The YAML profile is invalid or uses unsupported fields.',
    invalidFile: 'Select a non-empty YAML file under 1 MiB.',
  },
  zh: {
    home: '首页',
    rules: '规则',
    proxies: '代理',
    startBefore: '先启动 VPN，再查看当前生效的配置。',
    none: '此配置没有代理组。',
    connection: 'VPN 连接',
    profile: '配置',
    manage: '管理配置',
    idle: '未连接',
    starting: '正在连接',
    running: '已连接',
    stopping: '正在停止',
    cancelled: '未授予 VPN 权限',
    error: '无法连接',
    start: '启动 VPN',
    stop: '停止 VPN',
    direct: '内置直连规则',
    local: '本机 Mihomo 配置',
    import: '导入 YAML',
    reset: '恢复内置直连',
    hint: '内置配置默认直连。导入可信的 Mihomo YAML 后，流量将按你的规则分流。',
    limits: '先停止 VPN，再更换配置。导入的配置仅保存在本机。',
    engineFailure: 'Mihomo 启动失败，请检查 Android VPN 授权和配置。',
    badProfile: '此 YAML 配置无效或使用了不支持的字段。',
    invalidFile: '请选择不超过 1 MB 的非空 YAML 文件。',
  },
}

export default function AndroidHome() {
  // Android bypasses DesktopLayout. Its theme is synchronous; even a slow
  // or failed VPN status request must leave the first screen usable.
  useLoadingOverlay(true)
  const text = labels[navigator.language.startsWith('zh') ? 'zh' : 'en']
  const dark = useMediaQuery('(prefers-color-scheme: dark)')
  const theme = useMemo(() => {
    const tokens = dark ? defaultDarkTheme : defaultTheme
    return createTheme({
      palette: {
        mode: dark ? 'dark' : 'light',
        primary: { main: tokens.primary_color },
        background: { default: tokens.background_color },
      },
      typography: { fontFamily: tokens.font_family },
    })
  }, [dark])

  const {
    data,
    error: loadError,
    mutate,
  } = useSWR('android-vpn', androidVpn.status, {
    refreshInterval: 900,
  })
  const [pending, setPending] = useState(false)
  const [tab, setTab] = useState<'home' | 'proxies' | 'rules' | 'profiles'>(
    'home',
  )
  const [failure, setFailure] = useState<string | null>(null)
  const state = data?.state ?? 'idle'
  const active = state === 'running'
  const stateError =
    data?.error === 'invalid-profile'
      ? text.badProfile
      : data?.error && text.engineFailure
  const locked =
    !data || pending || state === 'starting' || state === 'stopping'

  const rules = useSWR(
    active && tab === 'rules' ? 'android-rules' : null,
    androidVpn.rules,
  )
  const groups = useSWR(
    active && tab === 'proxies' ? 'android-groups' : null,
    androidVpn.groups,
  )
  const chooseProxy = (group: string, member: string) => {
    setPending(true)
    setFailure(null)
    void runIntent(
      async () => {
        await androidVpn.select(group, member)
        await groups.mutate()
      },
      { id: 'android-vpn', errorNotice: false },
    )
      .catch((error: unknown) => setFailure(String(error)))
      .finally(() => setPending(false))
  }

  const execute = (command: () => Promise<AndroidVpnStatus>) => {
    setPending(true)
    setFailure(null)
    void runIntent(
      () => mutate(command(), { revalidate: true, throwOnError: true }),
      { id: 'android-vpn', errorNotice: false },
    )
      .catch((error: unknown) => setFailure(String(error)))
      .finally(() => setPending(false))
  }

  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      <Box
        sx={{
          height: '100dvh',
          pt: 'env(safe-area-inset-top)',
          pb: 'env(safe-area-inset-bottom)',
          bgcolor: 'background.default',
          display: 'flex',
          flexDirection: 'column',
        }}
      >
        <Box sx={{ flex: 1, minHeight: 0 }}>
          {tab === 'rules' &&
            (active && rules.data ? (
              <RulesList
                title={text.rules}
                rules={rules.data.rules}
                providerButton={
                  data?.profile === 'local' && (
                    <RuleAssistantSurface
                      chatAvailable={false}
                      refreshRules={rules.mutate}
                    />
                  )
                }
              />
            ) : (
              <BasePage title={text.rules}>
                {!active ? (
                  <Alert severity="info">{text.startBefore}</Alert>
                ) : rules.error ? (
                  <Alert severity="error">{String(rules.error)}</Alert>
                ) : (
                  <Typography>…</Typography>
                )}
              </BasePage>
            ))}
          {tab === 'proxies' && (
            <BasePage title={text.proxies}>
              <Stack spacing={2} sx={{ maxWidth: 560, mx: 'auto', py: 2 }}>
                {!active && <Alert severity="info">{text.startBefore}</Alert>}
                {active && !groups.data && !groups.error && (
                  <Typography>…</Typography>
                )}
                {active && groups.data?.groups.length === 0 && (
                  <Typography>{text.none}</Typography>
                )}
                {active && Boolean(groups.error) && (
                  <Alert severity="error">{String(groups.error)}</Alert>
                )}
                {failure && <Alert severity="error">{failure}</Alert>}
                {active &&
                  groups.data?.groups.map((group) => (
                    <EnhancedCard
                      key={group.name}
                      title={group.name}
                      icon={<AltRouteRounded />}
                    >
                      {group.selectable && group.members.length > 0 ? (
                        <TextField
                          select
                          fullWidth
                          size="small"
                          label={group.type}
                          value={
                            group.members.includes(group.now) ? group.now : ''
                          }
                          disabled={locked}
                          onChange={(event) =>
                            chooseProxy(group.name, event.target.value)
                          }
                        >
                          {group.members.map((member) => (
                            <MenuItem key={member} value={member}>
                              {member}
                            </MenuItem>
                          ))}
                        </TextField>
                      ) : (
                        <Typography variant="body2">
                          {group.now || group.type}
                        </Typography>
                      )}
                    </EnhancedCard>
                  ))}
              </Stack>
            </BasePage>
          )}
          {tab === 'profiles' && (
            <AndroidProfilesPage locked={locked || active} onChange={mutate} />
          )}
          {tab === 'home' && (
            <BasePage title={text.home}>
              <Stack spacing={2} sx={{ maxWidth: 560, mx: 'auto', py: 2 }}>
                <EnhancedCard title={text.connection} icon={<ShieldOutlined />}>
                  <Stack spacing={2}>
                    <Box aria-live="polite">
                      <Chip
                        label={text[state]}
                        color={active ? 'success' : 'default'}
                      />
                    </Box>
                    <Button
                      variant="contained"
                      size="large"
                      fullWidth
                      disabled={locked}
                      onClick={() =>
                        execute(active ? androidVpn.stop : androidVpn.start)
                      }
                    >
                      {active ? text.stop : text.start}
                    </Button>
                    {(failure || stateError || loadError) && (
                      <Alert severity="error">
                        {failure || stateError || String(loadError)}
                      </Alert>
                    )}
                  </Stack>
                </EnhancedCard>
                <EnhancedCard
                  title={text.profile}
                  icon={<SettingsEthernetRounded />}
                >
                  <Stack spacing={1.5}>
                    <Typography variant="subtitle1">
                      {data?.profile === 'local' ? text.local : text.direct}
                    </Typography>
                    <Typography variant="body2" color="text.secondary">
                      {text.hint}
                    </Typography>
                    <Button
                      variant="outlined"
                      onClick={() => setTab('profiles')}
                    >
                      {text.manage}
                    </Button>
                    <Typography variant="caption" color="text.secondary">
                      {text.limits}
                    </Typography>
                  </Stack>
                </EnhancedCard>
              </Stack>
            </BasePage>
          )}
        </Box>
        <BottomNavigation
          showLabels
          value={tab}
          onChange={(_, next: typeof tab) => {
            setFailure(null)
            setTab(next)
          }}
        >
          <BottomNavigationAction
            value="home"
            label={text.home}
            icon={<HomeRounded />}
          />
          <BottomNavigationAction
            value="profiles"
            label={text.profile}
            icon={<SettingsEthernetRounded />}
          />
          <BottomNavigationAction
            value="proxies"
            label={text.proxies}
            icon={<AltRouteRounded />}
          />
          <BottomNavigationAction
            value="rules"
            label={text.rules}
            icon={<RuleRounded />}
          />
        </BottomNavigation>
      </Box>
    </ThemeProvider>
  )
}
