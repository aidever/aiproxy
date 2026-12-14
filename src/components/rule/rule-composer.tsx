import {
  ArrowForwardRounded,
  ExpandMoreRounded,
  LockOutlined,
  SettingsOutlined,
} from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Checkbox,
  DialogActions,
  DialogContent,
  FormControlLabel,
  IconButton,
  MenuItem,
  Tab,
  Tabs,
  TextField,
  Typography,
} from '@mui/material'
import { useId, useRef, useState, type ComponentProps } from 'react'
import { useTranslation } from 'react-i18next'

import {
  isWebRules,
  type RuleContext,
  type RulePlan,
} from '@/services/ai-rules'

import { ChatAccounts, UsageLink } from './chat-accounts'

interface ComposerProps {
  context: RuleContext
  providerId: string
  selectProvider: (id: string) => void
  configure: () => void
  draft: string
  edit: (draft: string) => void
  includeEndpoints: boolean
  share: (value: boolean) => void
  pending: boolean
  propose: () => void
}

export const RuleComposer = ({
  context,
  providerId,
  selectProvider,
  configure,
  draft,
  edit,
  includeEndpoints,
  share,
  pending,
  propose,
}: ComposerProps) => {
  const { t } = useTranslation()
  const inputRef = useRef<HTMLTextAreaElement>(null)
  const countId = useId()
  const length = Array.from(draft.trim()).length
  const invalid = !length || length > 2000
  const target = context.targets.find(
    (name) => name !== 'DIRECT' && name !== 'REJECT' && name.length <= 36,
  )
  const groups = context.targets.filter(
    (name) => name !== 'DIRECT' && name !== 'REJECT',
  )
  const examples = [
    t('rules.ai.directExample'),
    target
      ? t('rules.ai.targetExample', { target })
      : t('rules.ai.rejectExample'),
  ]
  const selected = context.providers.find((p) => p.providerId === providerId)
  return (
    <>
      <DialogContent>
        <TextField
          inputRef={inputRef}
          fullWidth
          multiline
          minRows={3}
          maxRows={6}
          placeholder={t('rules.ai.placeholder')}
          value={draft}
          error={length > 2000}
          onChange={(e) => edit(e.target.value)}
          onKeyDown={(e) => {
            if (
              !pending &&
              e.key === 'Enter' &&
              (e.ctrlKey || e.metaKey) &&
              !e.repeat &&
              !e.nativeEvent.isComposing &&
              e.keyCode !== 229 &&
              !invalid
            ) {
              e.preventDefault()
              propose()
            }
          }}
          slotProps={{
            htmlInput: {
              'aria-label': t('rules.ai.prompt'),
              'aria-describedby': countId,
            },
            input: { readOnly: pending },
          }}
          sx={{
            '& textarea:not([aria-hidden])': {
              maxHeight: 'var(--rule-draft-height, 150px)',
              overflowY: 'auto !important',
            },
            '& .MuiInputBase-root': {
              fontSize: 16,
              borderRadius: 2,
              lineHeight: 1.55,
              alignItems: 'start',
            },
          }}
        />
        <Box
          sx={{
            display: 'flex',
            alignItems: 'center',
            mt: 0.75,
            gap: 1,
            justifyContent: 'space-between',
          }}
        >
          {groups.length > 0 && (
            <Box
              component="select"
              value=""
              aria-label={t('rules.ai.insert')}
              disabled={pending}
              onChange={(e) => {
                const text = '[' + e.currentTarget.value + ']'
                const from = inputRef.current?.selectionStart ?? draft.length
                const to = inputRef.current?.selectionEnd ?? from
                edit(draft.slice(0, from) + text + draft.slice(to))
                const el = inputRef.current
                el?.focus()
                requestAnimationFrame(() =>
                  el?.setSelectionRange(from + text.length, from + text.length),
                )
              }}
              sx={{
                maxWidth: '100%',
                width: 'auto',
                minWidth: 0,
                maxInlineSize: 'min(70%, 14em)',
                minHeight: 40,
                border: 0,
                color: (theme) =>
                  theme.palette.mode === 'dark'
                    ? theme.palette.primary.light
                    : theme.palette.primary.dark,
                bgcolor: 'transparent',
                font: 'inherit',
                fontSize: 14,
                py: 1,
                cursor: 'pointer',
                '& option': {
                  bgcolor: 'background.paper',
                  color: 'text.primary',
                },
              }}
            >
              <option value="" disabled>
                {t('rules.ai.insert')}
              </option>
              {groups.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
            </Box>
          )}
          <Typography
            variant="caption"
            sx={{
              flexShrink: 0,
              fontVariantNumeric: 'tabular-nums',
              ml: 'auto',
            }}
          >
            {length} / 2000
          </Typography>
        </Box>
        {!draft && (
          <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75, mt: 0.75 }}>
            {examples.map((text) => (
              <Button
                key={text}
                size="small"
                variant="text"
                color="inherit"
                sx={{
                  borderRadius: 2,
                  textAlign: 'start',
                  fontWeight: 400,
                  px: 1.25,
                  bgcolor: 'action.hover',
                  justifyContent: 'flex-start',
                  '&:hover': { bgcolor: 'action.selected' },
                }}
                onClick={() => {
                  edit(text)
                  inputRef.current?.focus()
                }}
              >
                {text}
              </Button>
            ))}
          </Box>
        )}
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mt: 2.5 }}>
          <TextField
            select
            label={t('rules.ai.model')}
            size="small"
            fullWidth
            value={providerId}
            disabled={pending}
            onChange={(e) => selectProvider(e.target.value)}
            sx={{
              minWidth: 0,
              '& .MuiSelect-select': { minWidth: 0, textOverflow: 'ellipsis' },
            }}
            slotProps={{
              select: {
                MenuProps: {
                  slotProps: {
                    paper: { sx: { maxWidth: 'calc(100vw - 32px)' } },
                  },
                },
              },
            }}
          >
            {context.providers.map(({ providerId: id, model, origin }) => (
              <MenuItem
                key={id}
                value={id}
                sx={{ whiteSpace: 'normal', overflowWrap: 'anywhere' }}
              >
                <Box sx={{ minWidth: 0 }}>
                  <Typography noWrap variant="body2" component="div">
                    {model} · {id}
                  </Typography>
                  <Typography
                    noWrap
                    variant="caption"
                    component="div"
                    color="text.secondary"
                  >
                    {origin}
                  </Typography>
                </Box>
              </MenuItem>
            ))}
          </TextField>
          {!isWebRules() && (
            <IconButton
              aria-label={t('rules.ai.configure')}
              title={t('rules.ai.configure')}
              disabled={pending}
              onClick={configure}
            >
              <SettingsOutlined fontSize="small" />
            </IconButton>
          )}
        </Box>
        {selected?.providerId === 'chatgpt' && !isWebRules() && (
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              flexWrap: 'wrap',
              gap: 1,
              mt: 0.75,
            }}
          >
            <Typography variant="body2" sx={{ flex: 1 }}>
              {t('rules.ai.chatPlan')} · <bdi>{selected.accountLabel}</bdi>
            </Typography>
            <UsageLink />
          </Box>
        )}
        <Box
          component="details"
          sx={{
            mt: 0.5,
            '&[open] summary svg:last-child': { transform: 'rotate(180deg)' },
          }}
        >
          <Box
            component="summary"
            sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}
          >
            <LockOutlined sx={{ fontSize: 16 }} />
            {includeEndpoints ? t('rules.ai.sharing') : t('rules.ai.private')}
            <ExpandMoreRounded sx={{ fontSize: 18 }} />
          </Box>
          <Typography variant="body2" sx={{ mb: 0.5 }}>
            {t('rules.ai.disclosure', { origin: selected?.origin })}
          </Typography>
          {context.nodes.length > 0 && (
            <FormControlLabel
              disabled={pending}
              control={
                <Checkbox
                  checked={includeEndpoints}
                  onChange={(e) => share(e.target.checked)}
                />
              }
              label={
                <Typography variant="body2">
                  {t('rules.ai.include', { total: context.nodes.length })}
                </Typography>
              }
            />
          )}
        </Box>
      </DialogContent>
      <DialogActions>
        <Typography
          variant="body2"
          sx={{ mr: 'auto', flex: '1 1 100px' }}
          color={length > 2000 ? 'error' : 'inherit'}
          id={countId}
        >
          {length > 2000
            ? t('rules.ai.tooLong', { excess: length - 2000 })
            : t('rules.ai.notApplied')}
        </Typography>
        <Button
          variant="contained"
          disabled={invalid || pending || !selected}
          onClick={propose}
          endIcon={!pending && <ArrowForwardRounded />}
        >
          {pending ? t('rules.ai.planning') : t('rules.ai.preview')}
        </Button>
      </DialogActions>
    </>
  )
}

export const RuleReview = ({ plan }: { plan: RulePlan }) => {
  const { t } = useTranslation()
  const warnings = plan.warnings
    .filter((w) => w !== 'New rules take precedence over existing matches.')
    .map((w) =>
      w === 'Destination port rules affect all hosts.'
        ? t('rules.ai.portWarning')
        : w,
    )
  const labels = {
    DOMAIN: t('rules.ai.domain'),
    'DOMAIN-SUFFIX': t('rules.ai.suffix'),
    'IP-CIDR': t('rules.ai.range'),
    'IP-CIDR6': t('rules.ai.range'),
    'DST-PORT': t('rules.ai.port'),
  }
  return (
    <>
      <Typography variant="caption" component="div" sx={{ mb: 1 }}>
        {t('rules.ai.profile')} · <bdi>{plan.profileId}</bdi>
      </Typography>
      <Typography sx={{ fontWeight: 600, mb: 0.5 }}>{plan.summary}</Typography>
      <Typography variant="body2" sx={{ mb: 1.5 }}>
        {t('rules.ai.priority', {
          before: plan.diff.beforeCount,
          after: plan.diff.afterCount,
        })}
      </Typography>
      <Box component="ul" sx={{ listStyle: 'none', p: 0, m: 0 }}>
        {plan.rules.map(({ kind, value, target }, i) => (
          <Box
            component="li"
            key={plan.diff.added[i]}
            sx={{
              display: 'grid',
              gridTemplateColumns: 'minmax(0, 1fr) auto minmax(0, 38%)',
              alignItems: 'center',
              gap: 1,
              py: 1.25,
              borderTop: 1,
              borderColor: 'divider',
            }}
          >
            <Box>
              <Typography variant="caption" component="div">
                {labels[kind]}
              </Typography>
              <Typography
                variant="body1"
                component="bdi"
                sx={{ fontWeight: 600 }}
              >
                {value}
              </Typography>
            </Box>
            <ArrowForwardRounded sx={{ fontSize: 19 }} />
            <Typography
              component="bdi"
              variant="body2"
              sx={{ fontWeight: 600 }}
            >
              {target === 'DIRECT'
                ? t('rules.ai.direct')
                : target === 'REJECT'
                  ? t('rules.ai.reject')
                  : target}
            </Typography>
          </Box>
        ))}
      </Box>
      {warnings.length > 0 && (
        <Alert severity="warning" sx={{ my: 1, whiteSpace: 'pre-line' }}>
          {warnings.join('\n')}
        </Alert>
      )}
      <Box component="details" sx={{ borderTop: 1, borderColor: 'divider' }}>
        <summary>{t('rules.ai.lines', { total: plan.rules.length })}</summary>
        <Box
          component="pre"
          dir="ltr"
          sx={{
            userSelect: 'text',
            whiteSpace: 'pre-wrap',
            m: 0,
            py: 1,
            px: 1.25,
            borderRadius: 1.5,
            bgcolor: 'action.hover',
            fontSize: 13,
            lineHeight: 1.65,
          }}
        >
          {plan.diff.added.map((line) => '+ ' + line).join('\n')}
        </Box>
      </Box>
    </>
  )
}

interface SetupProps {
  chatAvailable?: boolean
  active?: RuleContext['providers'][number]
  chat: Pick<
    ComponentProps<typeof ChatAccounts>,
    'changed' | 'onFailure' | 'setPending'
  >
  pending: boolean
  save: (input: {
    providerId: string
    baseUrl: string
    model: string
    apiKey?: string
  }) => void
}

export const RuleProviderSetup = ({
  pending,
  save,
  active,
  chat,
  chatAvailable = true,
}: SetupProps) => {
  const [tab, setTab] = useState(
    chatAvailable && (!active || active.providerId === 'chatgpt')
      ? 'chatgpt'
      : 'api',
  )
  const { t } = useTranslation()
  const formId = useId()
  return (
    <>
      <DialogContent>
        {chatAvailable && (
          <Tabs
            value={tab}
            onChange={(_, next) => {
              chat.onFailure(null)
              setTab(next)
            }}
            variant="fullWidth"
            aria-label={t('rules.ai.configure')}
            sx={{ mb: 2, borderBottom: 1, borderColor: 'divider' }}
          >
            <Tab
              value="chatgpt"
              disabled={pending}
              label="ChatGPT"
              sx={{ textTransform: 'none' }}
            />
            <Tab
              value="api"
              disabled={pending}
              label="Responses API"
              sx={{ textTransform: 'none' }}
            />
          </Tabs>
        )}
        {tab === 'chatgpt' ? (
          <ChatAccounts
            pending={pending}
            activeLabel={active?.accountLabel ?? undefined}
            {...chat}
          />
        ) : (
          <>
            <Typography variant="body2" sx={{ mb: 2 }}>
              {t('rules.ai.sessionOnly')}
            </Typography>
            <Box
              component="form"
              id={formId}
              autoComplete="off"
              sx={{ display: 'grid', gap: 2, pt: 0.75 }}
              onSubmit={(e) => {
                e.preventDefault()
                const data = new FormData(e.currentTarget)
                const read = (key: string) => String(data.get(key) ?? '').trim()
                save({
                  providerId: read('id'),
                  baseUrl: read('endpoint'),
                  model: read('model'),
                  apiKey: read('key') || undefined,
                })
              }}
            >
              <TextField
                label={t('rules.ai.name')}
                name="id"
                defaultValue={
                  (active?.providerId !== 'chatgpt' && active?.providerId) ||
                  'default'
                }
                size="small"
                required
                disabled={pending}
                slotProps={{
                  htmlInput: {
                    pattern: '[A-Za-z0-9_\\-]{1,48}',
                    maxLength: 48,
                  },
                }}
              />
              <TextField
                label={t('rules.ai.endpoint')}
                name="endpoint"
                type="url"
                placeholder="https://api.openai.com/v1"
                size="small"
                required
                disabled={pending}
              />
              <TextField
                label={t('rules.ai.model')}
                name="model"
                defaultValue={
                  active?.providerId !== 'chatgpt' ? active?.model : undefined
                }
                size="small"
                required
                disabled={pending}
              />
              <TextField
                label="API key"
                name="key"
                helperText={t('rules.ai.apiKeyHint')}
                type="password"
                size="small"
                autoComplete="new-password"
                disabled={pending}
              />
            </Box>
          </>
        )}
      </DialogContent>
      {tab === 'api' && (
        <DialogActions>
          <Button
            type="submit"
            form={formId}
            disabled={pending}
            variant="contained"
          >
            {t('shared.actions.save')}
          </Button>
        </DialogActions>
      )}
    </>
  )
}
