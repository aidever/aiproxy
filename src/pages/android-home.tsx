import SettingsEthernetRounded from '@mui/icons-material/SettingsEthernetRounded'
import ShieldOutlined from '@mui/icons-material/ShieldOutlined'
import {
  Alert,
  Box,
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
import { androidVpn, type AndroidVpnStatus } from '@/services/android-vpn'
import { mutate as runIntent } from '@/services/mutate'

import { defaultDarkTheme, defaultTheme } from './_theme'

const labels = {
  en: {
    home: 'Home',
    connection: 'VPN connection',
    profile: 'Profile',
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
    connection: 'VPN 连接',
    profile: '配置',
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
  const [failure, setFailure] = useState<string | null>(null)
  const state = data?.state ?? 'idle'
  const active = state === 'running'
  const stateError =
    data?.error === 'invalid-profile'
      ? text.badProfile
      : data?.error && text.engineFailure
  const locked =
    !data || pending || state === 'starting' || state === 'stopping'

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
        }}
      >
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
                  component="label"
                  variant="outlined"
                  disabled={locked || active}
                >
                  {text.import}
                  <input
                    hidden
                    type="file"
                    accept=".yaml,.yml,text/yaml,application/yaml,text/plain"
                    onChange={(event) => {
                      const file = event.currentTarget.files?.[0]
                      event.currentTarget.value = ''
                      if (!file || locked || active) return
                      if (file.size < 1 || file.size > 1_048_576) {
                        setFailure(text.invalidFile)
                        return
                      }
                      execute(async () =>
                        androidVpn.importProfile(await file.text()),
                      )
                    }}
                  />
                </Button>
                {data?.profile === 'local' && (
                  <Button
                    disabled={locked || active}
                    onClick={() => execute(androidVpn.resetProfile)}
                  >
                    {text.reset}
                  </Button>
                )}
                <Typography variant="caption" color="text.secondary">
                  {text.limits}
                </Typography>
              </Stack>
            </EnhancedCard>
          </Stack>
        </BasePage>
      </Box>
    </ThemeProvider>
  )
}
