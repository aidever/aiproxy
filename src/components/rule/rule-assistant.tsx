import {
  ArrowBackRounded,
  AutoAwesomeOutlined,
  CloseRounded,
  UndoRounded,
} from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  IconButton,
  LinearProgress,
  Snackbar,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { useAppRefreshers } from '@/providers/app-data-context'
import {
  applyRules,
  configureRuleProvider,
  isWebRules,
  previewRules,
  proposeRules,
  rollbackRules,
  type RuleContext,
  type RulePlan,
  type RuleReceipt,
} from '@/services/ai-rules'

import { UsageLink } from './chat-accounts'
import { RuleComposer, RuleProviderSetup, RuleReview } from './rule-composer'

const messages = {
  oauth_scope: 'rules.ai.noScope',
  oauth_cancelled: 'rules.ai.cancelled',
  oauth_invalid: 'rules.ai.signInAgain',
  oauth_limit: 'rules.ai.limit',
  oauth_unavailable: 'rules.ai.authUnavailable',
  invalid_request: 'rules.ai.invalid',
  sensitive_input: 'rules.ai.sensitive',
  provider_unavailable: 'rules.ai.noModel',
  upstream_failed: 'rules.ai.upstream',
  invalid_proposal: 'rules.ai.unsupported',
  conflict: 'rules.ai.stale',
  unavailable: 'rules.ai.unavailable',
  rejected: 'rules.ai.rejected',
} as const

function errorKey(error: unknown) {
  const code =
    error && typeof error === 'object' && 'code' in error
      ? error.code
      : undefined
  return typeof code === 'string' && Object.hasOwn(messages, code)
    ? messages[code as keyof typeof messages]
    : undefined
}

type Receipt = RuleReceipt & { total: number }
type Task =
  | 'connecting'
  | 'loading'
  | 'planning'
  | 'applying'
  | 'saving'
  | 'undoing'
type Fault =
  | (typeof messages)[keyof typeof messages]
  | 'rules.ai.failed'
  | 'rules.ai.unknown'
  | 'rules.ai.revoke'
  | 'rules.ai.refreshFailed'

export const RuleAssistant = () => {
  const { refreshRules } = useAppRefreshers()
  return <RuleAssistantSurface refreshRules={refreshRules} />
}

export const RuleAssistantSurface = ({
  refreshRules,
  chatAvailable = true,
}: {
  refreshRules: () => Promise<unknown>
  chatAvailable?: boolean
}) => {
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState('')
  const [context, setContext] = useState<RuleContext>()
  const [plan, setPlan] = useState<RulePlan>()
  const [receipt, setReceipt] = useState<Receipt>()
  const [providerId, setProviderId] = useState('')
  const [includeEndpoints, setIncludeEndpoints] = useState(false)
  const [setup, setSetup] = useState(false)
  const [task, setTask] = useState<Task>()
  const [fault, setFault] = useState<Fault>()
  const [checked, setChecked] =
    useState<Pick<RuleContext, 'profileId' | 'ruleCount'>>()
  const chatFailure = useCallback(
    (error: unknown) =>
      setFault(
        error == null
          ? undefined
          : (errorKey(error) ?? 'rules.ai.authUnavailable'),
      ),
    [],
  )
  const [reverted, setReverted] = useState(false)
  const titleId = useId()
  const dialogRef = useRef<HTMLDivElement>(null)
  const headingRef = useRef<HTMLHeadingElement>(null)
  const runIdRef = useRef(0)
  const writing = task === 'applying' || task === 'undoing' || task === 'saving'

  useEffect(() => {
    const viewport = window.visualViewport
    if (!open || !viewport) return
    const fit = () => {
      const root = dialogRef.current
      if (!root) return
      root.style.height = viewport.height + 'px'
      root.style.top = viewport.offsetTop + 'px'
      root.style.setProperty(
        '--rule-draft-height',
        Math.max(50, viewport.height - 221) + 'px',
      )
    }
    fit()
    viewport.addEventListener('resize', fit)
    viewport.addEventListener('scroll', fit)
    return () => {
      viewport.removeEventListener('resize', fit)
      viewport.removeEventListener('scroll', fit)
    }
  }, [open])

  const load = async (preferred = providerId, verifyRevoke = false) => {
    const id = ++runIdRef.current
    setChecked(undefined)
    setTask('loading')
    setPlan(undefined)
    setContext(undefined)
    setFault(undefined)
    setIncludeEndpoints(false)
    setSetup(false)
    try {
      const next = await previewRules()
      if (runIdRef.current !== id) return
      setContext(next)
      setProviderId(
        next.providers.some((p) => p.providerId === preferred)
          ? preferred
          : (next.providers[0]?.providerId ?? ''),
      )
      setSetup(!next.providers.length && !isWebRules())
      if (verifyRevoke) setFault('rules.ai.revoke')
    } catch (error) {
      if (runIdRef.current === id)
        setFault(errorKey(error) ?? 'rules.ai.failed')
    } finally {
      if (runIdRef.current === id) setTask(undefined)
    }
  }

  const close = () => {
    if (writing) return
    runIdRef.current++
    setOpen(false)
    setTask(undefined)
    setPlan(undefined)
    setContext(undefined)
    setFault(undefined)
    setSetup(false)
    setIncludeEndpoints(false)
  }

  const propose = async () => {
    if (!context || task || plan || !providerId || !draft.trim()) return
    const id = ++runIdRef.current
    // A disabled submit loses focus to the document before the dialog trap runs.
    headingRef.current?.focus({ preventScroll: true })
    setTask('planning')
    setFault(undefined)
    try {
      const next = await proposeRules(
        {
          profileId: context.profileId,
          revision: context.revision,
          instruction: draft.trim(),
          includeEndpoints,
          providerId,
        },
        context.ruleCount,
      )
      if (runIdRef.current !== id) return
      setPlan(next)
      headingRef.current?.focus()
    } catch (error) {
      if (runIdRef.current === id)
        setFault(errorKey(error) ?? 'rules.ai.failed')
    } finally {
      if (runIdRef.current === id) {
        setTask(undefined)
        setIncludeEndpoints(false)
      }
    }
  }

  const save = useLockFn(
    async (input: Parameters<typeof configureRuleProvider>[0]) => {
      setTask('saving')
      setFault(undefined)
      try {
        const provider = await configureRuleProvider(input)
        await load(provider.providerId)
      } catch (error) {
        setFault(errorKey(error) ?? 'rules.ai.failed')
        setTask(undefined)
      }
    },
  )

  const commit = useLockFn(async (change: RulePlan | Receipt) => {
    const applying = 'proposalId' in change
    setTask(applying ? 'applying' : 'undoing')
    setFault(undefined)
    try {
      if (applying) {
        const saved = await applyRules(change)
        setReceipt({ ...saved, total: change.rules.length })
        setDraft('')
        setPlan(undefined)
        setContext(undefined)
        setOpen(false)
      } else {
        await rollbackRules(change)
        setReceipt(undefined)
        setReverted(true)
      }
      try {
        await refreshRules()
      } catch {
        setFault('rules.ai.refreshFailed')
      }
    } catch (error) {
      const failure = errorKey(error)
      // The host consumes a proposal on the first write attempt. Never retry that ticket.
      setReceipt(undefined)
      setPlan(undefined)
      setContext(undefined)
      setOpen(true)
      setFault(failure ?? 'rules.ai.unknown')
      const [snapshot] = await Promise.allSettled([
        previewRules(),
        refreshRules(),
      ])
      if (snapshot.status === 'fulfilled') {
        const { profileId, ruleCount } = snapshot.value
        setChecked({ profileId, ruleCount })
      }
    } finally {
      setTask(undefined)
    }
  })

  const needsRefresh =
    fault === 'rules.ai.stale' || fault === 'rules.ai.unknown'
  const missing = context && !context.providers.length && isWebRules()
  const busy = !!task
  const back = setup && !!context?.providers.length
  const headingText = plan
    ? t('rules.ai.review')
    : setup
      ? t('rules.ai.configure')
      : t('rules.ai.title')
  return (
    <>
      <Button
        variant="contained"
        size="small"
        startIcon={<AutoAwesomeOutlined />}
        disabled={writing && !open}
        onClick={() => {
          setOpen(true)
          setReverted(false)
          void load()
        }}
        sx={{
          textTransform: 'none',
          whiteSpace: 'nowrap',
          '&:not(.Mui-disabled)': { bgcolor: 'primary.dark', color: '#fff' },
          minHeight: 34,
          '@media (max-width:480px)': { minHeight: 44 },
          '&:focus-visible': {
            outline: '2px solid currentColor !important',
            outlineOffset: -4,
          },
        }}
      >
        {t('rules.ai.title')}
      </Button>

      <Dialog
        ref={dialogRef}
        open={open}
        onClose={close}
        fullWidth
        maxWidth={false}
        aria-labelledby={titleId}
        slotProps={{
          paper: {
            sx: {
              m: 1.25,
              maxWidth: 'calc(100% - 20px)',
              backgroundImage: 'none',
              '& .MuiButton-contained.MuiButton-colorPrimary, & .MuiButton-text.MuiButton-colorPrimary':
                {
                  fontWeight: 600,
                },
              '& .MuiButton-contained.MuiButton-colorPrimary:not(.Mui-disabled)':
                {
                  bgcolor: (theme) => theme.palette.primary.dark,
                  color: '#fff',
                },
              '& .MuiButton-text.MuiButton-colorPrimary:not(.Mui-disabled)': {
                color: (theme) =>
                  theme.palette.mode === 'dark'
                    ? theme.palette.primary.light
                    : theme.palette.primary.dark,
              },
              '& .MuiDialogActions-root > :not(:first-of-type)': { ml: 0 },
              width: 'min(560px, calc(100% - 20px))',
              borderRadius: 3,
              maxHeight:
                'calc(100% - 20px - env(safe-area-inset-top,0px) - env(safe-area-inset-bottom,0px))',
              overflowWrap: 'anywhere',
              '& .MuiDialogTitle-root, & .MuiDialogContent-root, & .MuiDialogActions-root':
                {
                  px: { xs: 2, sm: 3 },
                },
              '& .MuiDialogContent-root': {
                py: 1.25,
                overscrollBehavior: 'contain',
                minHeight: 0,
              },
              '& .MuiDialogActions-root': {
                pt: 1.5,
                borderTop: 1,
                borderColor: 'divider',
                pb: { xs: 1.5, sm: 2 },
                gap: 1,
                flexWrap: 'wrap',
              },
              '& .MuiButton-root': {
                borderRadius: 2,
                minHeight: 40,
                textTransform: 'none',
                lineHeight: 1.4,
              },
              '& .MuiIconButton-root': { width: 40, height: 40 },
              '& summary': {
                cursor: 'pointer',
                fontFamily: (theme) => theme.typography.fontFamily,
                fontSize: 14,
                lineHeight: 1.45,
                paddingBlock: '10px',
              },
              '& summary:focus-visible, & select:focus-visible, & button:focus-visible, & [role=combobox]:focus-visible':
                {
                  outline: (theme) =>
                    '2px solid ' + theme.palette.primary.main + ' !important',
                  outlineOffset: 1,
                },
              '@media(max-width:480px)': {
                '& .MuiButton-root, & .MuiIconButton-root, & summary': {
                  minHeight: 44,
                },
                '& .MuiIconButton-root': { width: 44 },
              },
              '@media(max-height:400px)': {
                '& .MuiButton-root, & .MuiIconButton-root': { minHeight: 40 },
                '& .MuiDialogContent-root': { pt: 0.75, pb: 0.5 },
                '& .MuiDialogTitle-root, & .MuiDialogActions-root': { py: 0.5 },
              },
            },
          },
        }}
      >
        <DialogTitle
          id={titleId}
          component="div"
          sx={{
            display: 'flex',
            alignItems: 'center',
            gap: 1,
            pt: 1.5,
            pb: 0.5,
          }}
        >
          {back ? (
            <IconButton
              disabled={busy}
              aria-label={t('shared.actions.previous')}
              onClick={() => {
                setPlan(undefined)
                setSetup(false)
                setFault(undefined)
              }}
            >
              <ArrowBackRounded fontSize="small" />
            </IconButton>
          ) : (
            <AutoAwesomeOutlined color="primary" fontSize="small" />
          )}
          <Typography
            component="h2"
            ref={headingRef}
            tabIndex={-1}
            sx={{ fontSize: 18, fontWeight: 600, flex: 1 }}
          >
            {headingText}
          </Typography>
          <IconButton
            disabled={writing}
            aria-label={t('shared.actions.close')}
            onClick={close}
          >
            <CloseRounded fontSize="small" />
          </IconButton>
        </DialogTitle>
        {busy && (
          <LinearProgress
            aria-label={headingText}
            sx={{ flexShrink: 0, height: 2 }}
          />
        )}
        {open && fault && (
          <Alert
            severity="error"
            sx={{
              flexShrink: 1,
              overflowY: 'auto',
              minHeight: 40,
              mx: 2,
              mb: 0.5,
            }}
          >
            {t(fault)}
            {fault === 'rules.ai.limit' && chatAvailable && !isWebRules() && (
              <Box sx={{ mt: 1 }}>
                <UsageLink primary />
              </Box>
            )}
          </Alert>
        )}
        {!context || needsRefresh || missing ? (
          <>
            <DialogContent>
              {checked && (
                <Typography variant="body2">
                  {t('rules.ai.currentCount', {
                    id: checked.profileId,
                    total: checked.ruleCount,
                  })}
                </Typography>
              )}
              {missing ? (
                <Typography variant="body2">
                  {t('rules.ai.webSetup')}
                </Typography>
              ) : (
                busy && (
                  <Typography role="status">
                    {t('shared.statuses.loading')}
                  </Typography>
                )
              )}
            </DialogContent>
            {!busy && (
              <DialogActions>
                <Button onClick={() => void load()} variant="outlined">
                  {t('shared.actions.retry')}
                </Button>
              </DialogActions>
            )}
          </>
        ) : setup ? (
          <RuleProviderSetup
            save={save}
            chatAvailable={chatAvailable}
            pending={busy}
            active={context.providers.find((p) => p.providerId === providerId)}
            chat={{
              changed: (id, verify) => void load(id, verify),
              onFailure: chatFailure,
              setPending: (value, connecting) => {
                if (value) setFault(undefined)
                setTask((current) =>
                  value
                    ? connecting
                      ? 'connecting'
                      : 'saving'
                    : current === 'saving' || current === 'connecting'
                      ? undefined
                      : current,
                )
              },
            }}
          />
        ) : plan ? (
          <>
            <DialogContent>
              <RuleReview plan={plan} />
            </DialogContent>
            <DialogActions>
              <Button
                disabled={busy}
                onClick={() => {
                  setPlan(undefined)
                  setFault(undefined)
                }}
              >
                {t('rules.ai.revise')}
              </Button>
              <Button
                variant="contained"
                disabled={busy}
                onClick={() => void commit(plan)}
              >
                {busy
                  ? t('shared.statuses.saving')
                  : t('rules.ai.apply', { total: plan.rules.length })}
              </Button>
            </DialogActions>
          </>
        ) : (
          <RuleComposer
            context={context}
            draft={draft}
            edit={(text) => {
              setDraft(text)
              setFault(undefined)
            }}
            providerId={providerId}
            selectProvider={(id) => {
              setProviderId(id)
              setPlan(undefined)
              setFault(undefined)
              setIncludeEndpoints(false)
            }}
            configure={() => {
              setSetup(true)
              setFault(undefined)
              setIncludeEndpoints(false)
            }}
            includeEndpoints={includeEndpoints}
            share={setIncludeEndpoints}
            pending={busy}
            propose={propose}
          />
        )}
      </Dialog>

      <Snackbar
        open={!open && (!!receipt || reverted)}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
      >
        <Alert
          severity={fault ? 'warning' : 'success'}
          sx={{
            alignItems: 'center',
            maxWidth: '100%',
            overflowWrap: 'anywhere',
          }}
          action={
            <Box sx={{ display: 'flex', alignItems: 'center' }}>
              {receipt && (
                <Button
                  color="inherit"
                  disabled={writing}
                  onClick={() => void commit(receipt)}
                  startIcon={<UndoRounded />}
                  sx={{ minHeight: 44, textTransform: 'none' }}
                >
                  {t('rules.ai.undo')}
                </Button>
              )}
              <IconButton
                color="inherit"
                disabled={writing}
                aria-label={t('shared.actions.close')}
                onClick={() => {
                  setReceipt(undefined)
                  setReverted(false)
                  setFault(undefined)
                }}
              >
                <CloseRounded fontSize="small" />
              </IconButton>
            </Box>
          }
        >
          {fault
            ? t(fault)
            : receipt
              ? t('rules.ai.applied', { total: receipt.total })
              : t('rules.ai.reverted')}
        </Alert>
      </Snackbar>
    </>
  )
}
