import { AccountCircleOutlined, OpenInNewRounded } from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  MenuItem,
  TextField,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  chatAccounts,
  chatModels,
  connectChat,
  disconnectChat,
  selectChat,
  type ChatAccount,
  type ChatModels,
} from '@/services/ai-rules'
import { showNotice } from '@/services/notice-service'
import { openExternalUrl } from '@/utils/open-external-url'

export const UsageLink = ({ primary = false }: { primary?: boolean }) => {
  const { t } = useTranslation()
  return (
    <Button
      variant={primary ? 'contained' : 'text'}
      size="small"
      endIcon={<OpenInNewRounded />}
      onClick={() =>
        void openExternalUrl('https://chatgpt.com/settings/usage').catch(
          showNotice.error,
        )
      }
    >
      {t('rules.ai.manage')}
    </Button>
  )
}

interface Props {
  activeLabel?: string
  changed: (selected?: string, verifyRevoke?: boolean) => void
  onFailure: (error: unknown) => void
  pending: boolean
  setPending: (pending: boolean, connecting?: boolean) => void
}

export const ChatAccounts = ({
  activeLabel,
  changed,
  onFailure,
  pending,
  setPending,
}: Props) => {
  const { t } = useTranslation()
  const aliveRef = useRef(false)
  const [accounts, setAccounts] = useState<ChatAccount[]>()
  const [picked, setPicked] = useState('')
  const [selection, setSelection] = useState<ChatModels>()
  const [model, setModel] = useState('')
  const [welcome, setWelcome] = useState(false)
  const [waiting, setWaiting] = useState(false)
  const current = accounts?.find((a) => a.accountId === picked)
  useEffect(() => {
    let live = true
    aliveRef.current = true
    chatAccounts()
      .then((list) => {
        if (!live) return
        setAccounts(list)
        setPicked(
          list.find((a) => a.label === activeLabel)?.accountId ??
            list[0]?.accountId ??
            '',
        )
      })
      .catch((error) => {
        if (live) {
          setAccounts([])
          onFailure(error)
        }
      })
    return () => {
      live = false
      aliveRef.current = false
    }
  }, [activeLabel, onFailure])

  const run = useLockFn(
    async (action: 'models' | 'connect' | 'select' | 'disconnect') => {
      setPending(true, action === 'connect')
      setWaiting(action === 'connect')
      try {
        if (action === 'disconnect') {
          await disconnectChat(picked)
          changed()
        } else if (action === 'select' && selection && model) {
          const saved = await selectChat(selection.accountId, model)
          changed(saved.providerId)
        } else {
          const result =
            action === 'models'
              ? await chatModels(picked)
              : await connectChat(picked || null)
          if (!aliveRef.current) return
          if (!result.models.length) throw new Error('empty model list')
          setSelection(result)
          setModel('')
          setWelcome(action === 'connect' && result.firstUse)
        }
      } catch (error) {
        if (!aliveRef.current) return
        // Local credentials are cleared even if the remote revocation did not respond.
        if (action === 'disconnect') changed(undefined, true)
        else onFailure(error)
      } finally {
        if (aliveRef.current) {
          setWaiting(false)
          setPending(false)
        }
      }
    },
  )
  if (!accounts)
    return <Typography role="status">{t('shared.statuses.loading')}</Typography>
  return (
    <>
      {selection ? (
        <>
          <Typography
            sx={{
              mb: 1.5,
              display: 'flex',
              gap: 1,
              alignItems: 'center',
              fontWeight: 600,
            }}
          >
            <AccountCircleOutlined fontSize="small" />
            <bdi>{selection.label}</bdi>
          </Typography>
          <TextField
            fullWidth
            select
            size="small"
            label={t('rules.ai.choose')}
            value={model}
            disabled={pending}
            onChange={(e) => setModel(e.target.value)}
          >
            {selection.models.map((m) => (
              <MenuItem value={m.slug} key={m.slug}>
                {m.displayName || m.slug}
              </MenuItem>
            ))}
          </TextField>
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              flexWrap: 'wrap',
              gap: 1,
              mt: 2,
            }}
          >
            <UsageLink />
            <Button
              variant="contained"
              disabled={!model || pending}
              onClick={() => void run('select')}
            >
              {t('rules.ai.activate')}
            </Button>
          </Box>
        </>
      ) : (
        <>
          {accounts.length > 0 && (
            <TextField
              fullWidth
              select
              size="small"
              label={t('rules.ai.account')}
              value={picked}
              disabled={pending}
              onChange={(e) => setPicked(e.target.value)}
              sx={{ mb: 1.5 }}
              slotProps={{
                select: { displayEmpty: true },
                inputLabel: { shrink: true },
              }}
            >
              {accounts.map((a) => (
                <MenuItem key={a.accountId} value={a.accountId}>
                  <bdi>
                    {a.label}
                    {a.label === activeLabel
                      ? ' · ' + t('rules.ai.current')
                      : ''}
                  </bdi>
                </MenuItem>
              ))}
              <MenuItem value="">{t('rules.ai.addAccount')}</MenuItem>
            </TextField>
          )}
          {current?.connected ? (
            <Box
              sx={{
                display: 'flex',
                alignItems: 'center',
                gap: 1,
                justifyContent: 'space-between',
                flexWrap: 'wrap',
              }}
            >
              <Button
                color="inherit"
                disabled={pending}
                onClick={() => void run('disconnect')}
              >
                {t('rules.ai.disconnect')}
              </Button>
              <Button
                variant="contained"
                disabled={pending}
                onClick={() => void run('models')}
              >
                {t('rules.ai.choose')}
              </Button>
            </Box>
          ) : (
            <>
              <Typography variant="body2" sx={{ mb: 2 }}>
                {t('rules.ai.welcome')}
              </Typography>
              <Button
                data-oai-siwc-button=""
                color="inherit"
                fullWidth
                disabled={pending}
                variant="contained"
                onClick={() => void run('connect')}
                sx={({ palette }) => ({
                  bgcolor: palette.text.primary,
                  color: palette.background.default,
                  borderRadius: '100px',
                  minHeight: 46,
                  fontWeight: 600,
                  '&:hover': { bgcolor: palette.text.primary, opacity: 0.9 },
                })}
              >
                Continue with ChatGPT
              </Button>
              {waiting && (
                <Alert severity="info" sx={{ mt: 1 }}>
                  {t('rules.ai.waiting')}
                </Alert>
              )}
            </>
          )}
        </>
      )}
      {welcome && (
        <Dialog
          open
          onClose={() => setWelcome(false)}
          maxWidth="xs"
          aria-labelledby="chatgpt-welcome"
        >
          <DialogTitle id="chatgpt-welcome">
            {t('rules.ai.chatPlan')}
          </DialogTitle>
          <DialogContent>{t('rules.ai.welcome')}</DialogContent>
          <DialogActions>
            <UsageLink />
            <Button variant="contained" onClick={() => setWelcome(false)}>
              {t('rules.ai.gotIt')}
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </>
  )
}
