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
import { useEffect, useId, useRef, useState } from 'react'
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

import { RuleComposer, RuleProviderSetup, RuleReview } from './rule-composer'

const messages = {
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
type Task = 'loading' | 'planning' | 'applying' | 'saving' | 'undoing'
type Fault =
  | (typeof messages)[keyof typeof messages]
  | 'rules.ai.failed'
  | 'rules.ai.unknown'
  | 'rules.ai.refreshFailed'

export const RuleAssistant = () => {
  const { t } = useTranslation()
  const { refreshRules } = useAppRefreshers()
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
  const [reverted, setReverted] = useState(false)
  const titleId = useId()
  const paperRef = useRef<HTMLDivElement>(null)
  const headingRef = useRef<HTMLHeadingElement>(null)
  const runIdRef = useRef(0)
  const writing = task === 'applying' || task === 'undoing' || task === 'saving'

  useEffect(() => {
    const viewport = window.visualViewport
    if (!open || !viewport) return
    const fit = () => {
      const root = paperRef.current?.closest<HTMLElement>('[role=presentation]')
      if (!root) return
      root.style.height = viewport.height + 'px'
      root.style.top = viewport.offsetTop + 'px'
    }
    fit()
    viewport.addEventListener('resize', fit)
    viewport.addEventListener('scroll', fit)
    return () => {
      viewport.removeEventListener('resize', fit)
      viewport.removeEventListener('scroll', fit)
    }
  }, [open])

  const load = async (preferred = providerId) => {
    const id = ++runIdRef.current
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
      if (!failure || failure === 'rules.ai.stale') {
        setReceipt(undefined)
        setPlan(undefined)
        setContext(undefined)
        setOpen(true)
        setFault(failure ?? 'rules.ai.unknown')
        await Promise.allSettled([previewRules(), refreshRules()])
      } else {
        setFault(failure)
      }
    } finally {
      setTask(undefined)
    }
  })

  const needsRefresh =
    fault === 'rules.ai.stale' || fault === 'rules.ai.unknown'
  const missing = context && !context.providers.length && isWebRules()
  const busy = !!task
  const back = plan || (setup && !!context?.providers.length)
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
        open={open}
        onClose={close}
        fullWidth
        maxWidth={false}
        aria-labelledby={titleId}
        slotProps={{
          paper: {
            ref: paperRef,
            sx: {
              m: 1.25,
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
                pt: 1.25,
                pb: { xs: 1.5, sm: 2 },
                gap: 1,
                flexWrap: 'wrap',
              },
              '& .MuiButton-root': {
                minHeight: 40,
                textTransform: 'none',
                lineHeight: 1.4,
              },
              '& .MuiIconButton-root': { width: 40, height: 40 },
              '& summary': {
                cursor: 'pointer',
                fontSize: 14,
                lineHeight: 1.45,
                paddingBlock: '10px',
              },
              '& summary:focus-visible, & button:focus-visible, & [role=combobox]:focus-visible':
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
          </Alert>
        )}
        {!context || needsRefresh || missing ? (
          <>
            <DialogContent>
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
          <RuleProviderSetup save={save} pending={busy} />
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
