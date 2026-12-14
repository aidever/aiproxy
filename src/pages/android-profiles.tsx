import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogTitle,
  Stack,
  TextField,
  Typography,
} from '@mui/material'
import { useState } from 'react'
import useSWR from 'swr'

import { BasePage } from '@/components/base/base-page'
import { ProfileBox } from '@/components/profile/profile-box'
import { androidVpn, type AndroidProfiles } from '@/services/android-vpn'
import { mutate as runIntent } from '@/services/mutate'

const labels = {
  en: {
    profile: 'Profiles',
    direct: 'Built-in direct rules',
    import: 'Import YAML',
    subscribe: 'Add subscription',
    url: 'HTTPS subscription URL',
    update: 'Refresh',
    remove: 'Delete',
    confirm: 'Delete this local profile?',
    cancel: 'Cancel',
    select: 'Activate',
    loading: 'Loading…',
    limits: 'Stop VPN before changing profiles. Profiles stay on this device.',
    formats:
      'Use complete Mihomo YAML with rules. Offline inline providers are supported; remote providers and provider file paths are not.',
    invalid: 'Select a non-empty YAML file under 1 MiB.',
  },
  zh: {
    profile: '配置',
    direct: '内置直连规则',
    import: '导入 YAML',
    subscribe: '添加订阅',
    url: 'HTTPS 订阅链接',
    update: '更新',
    remove: '删除',
    confirm: '删除此本机配置？',
    cancel: '取消',
    select: '启用',
    loading: '正在加载…',
    limits: '先停止 VPN，再更换配置。导入的配置仅保存在本机。',
    formats:
      '请使用包含规则的完整 Mihomo YAML。支持离线内联节点集和规则集，不支持远程规则集、远程节点集或本地提供器路径。',
    invalid: '请选择不超过 1 MB 的非空 YAML 文件。',
  },
}

export default function AndroidProfilesPage({
  locked,
  onChange,
}: {
  locked: boolean
  onChange: () => Promise<unknown>
}) {
  const t = labels[navigator.language.startsWith('zh') ? 'zh' : 'en']
  const { data, error, mutate } = useSWR(
    'android-profiles',
    androidVpn.profiles,
  )
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const [subscription, setSubscription] = useState('')
  const [deleteId, setDeleteId] = useState<string | null>(null)
  const disabled = locked || busy

  const execute = (command: () => Promise<AndroidProfiles>) => {
    setBusy(true)
    setFailure(null)
    void runIntent(
      async () => {
        await mutate(command(), { revalidate: true, throwOnError: true })
        await onChange()
      },
      { id: 'android-vpn', errorNotice: false },
    )
      .catch((error: unknown) => setFailure(String(error)))
      .finally(() => setBusy(false))
  }

  return (
    <BasePage title={t.profile}>
      <Stack spacing={2} sx={{ maxWidth: 560, mx: 'auto', py: 2 }}>
        {(failure || error) && (
          <Alert severity="error">{failure || String(error)}</Alert>
        )}
        {!data && !error && <Typography>{t.loading}</Typography>}
        <Typography variant="body2" color="text.secondary">
          {t.limits}
        </Typography>
        <Typography variant="body2" color="text.secondary">
          {t.formats}
        </Typography>
        <ProfileBox aria-selected={!data?.active}>
          <Stack
            direction="row"
            sx={{
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 1,
            }}
          >
            <Typography component="h2">{t.direct}</Typography>
            <Button
              disabled={disabled || !data?.active}
              onClick={() => execute(() => androidVpn.activate(null))}
            >
              {t.select}
            </Button>
          </Stack>
        </ProfileBox>
        {data?.profiles.map((profile) => (
          <ProfileBox
            key={profile.id}
            aria-selected={data.active === profile.id}
          >
            <Typography component="h2" sx={{ overflowWrap: 'anywhere' }}>
              {profile.name}
            </Typography>
            <Stack direction="row" sx={{ flexWrap: 'wrap' }}>
              <Button
                disabled={disabled || data.active === profile.id}
                onClick={() => execute(() => androidVpn.activate(profile.id))}
              >
                {t.select}
              </Button>
              {profile.remote && (
                <Button
                  disabled={disabled}
                  onClick={() =>
                    execute(() => androidVpn.refreshSubscription(profile.id))
                  }
                >
                  {t.update}
                </Button>
              )}
              <Button
                color="error"
                disabled={disabled}
                onClick={() => setDeleteId(profile.id)}
              >
                {t.remove}
              </Button>
            </Stack>
          </ProfileBox>
        ))}
        <Button component="label" variant="outlined" disabled={disabled}>
          {t.import}
          <input
            hidden
            type="file"
            accept=".yaml,.yml,text/yaml,application/yaml,text/plain"
            onChange={(event) => {
              const file = event.currentTarget.files?.[0]
              event.currentTarget.value = ''
              if (!file || disabled) return
              if (file.size < 1 || file.size > 1_048_576) {
                setFailure(t.invalid)
                return
              }
              execute(async () =>
                androidVpn.importProfile(
                  file.name.slice(0, 120),
                  await file.text(),
                ),
              )
            }}
          />
        </Button>
        <Box
          component="form"
          onSubmit={(event) => {
            event.preventDefault()
            if (disabled || !subscription.trim()) return
            const url = subscription
            execute(async () => {
              const result = await androidVpn.subscribe(url)
              setSubscription('')
              return result
            })
          }}
        >
          <Stack spacing={1}>
            <TextField
              label={t.url}
              type="url"
              size="small"
              value={subscription}
              disabled={disabled}
              onChange={(event) => setSubscription(event.target.value)}
              autoComplete="off"
            />
            <Button
              type="submit"
              variant="contained"
              disabled={disabled || !subscription.trim()}
            >
              {t.subscribe}
            </Button>
          </Stack>
        </Box>
      </Stack>
      <Dialog open={deleteId !== null} onClose={() => setDeleteId(null)}>
        <DialogTitle>{t.confirm}</DialogTitle>
        <DialogActions>
          <Button onClick={() => setDeleteId(null)}>{t.cancel}</Button>
          <Button
            color="error"
            onClick={() => {
              const id = deleteId
              setDeleteId(null)
              if (id !== null) execute(() => androidVpn.remove(id))
            }}
          >
            {t.remove}
          </Button>
        </DialogActions>
      </Dialog>
    </BasePage>
  )
}
