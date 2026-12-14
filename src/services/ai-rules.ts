import { invoke } from '@tauri-apps/api/core'

import { mutate } from '@/services/mutate'

interface Revision {
  profileId: string
  revision: string
}

interface Provider {
  accountLabel?: string | null
  providerId: string
  origin: string
  model: string
}

export interface RuleContext extends Revision {
  targets: string[]
  nodes: { protocol: string; host: string; port: number }[]
  ruleCount: number
  providers: Provider[]
}

export interface RulePlan extends Revision {
  proposalId: string
  summary: string
  rules: {
    kind: 'DOMAIN' | 'DOMAIN-SUFFIX' | 'IP-CIDR' | 'IP-CIDR6' | 'DST-PORT'
    value: string
    target: string
  }[]
  warnings: string[]
  diff: {
    position: 'prepend'
    beforeCount: number
    afterCount: number
    added: string[]
  }
}

export interface RuleReceipt extends Revision {
  rollbackId: string
}

type PlanInput = Revision & {
  instruction: string
  includeEndpoints: boolean
  providerId: string
}

interface ProviderInput {
  providerId: string
  baseUrl: string
  model: string
  apiKey?: string
}

export const isWebRules = () =>
  '__VERGE_HEADLESS__' in window && window.__VERGE_HEADLESS__ === true

type Operation = 'preview' | 'propose' | 'apply' | 'rollback'

async function request<T>(operation: Operation, body: object): Promise<T> {
  if (!isWebRules()) return invoke<T>(`ai_${operation}`, { request: body })

  const controller = new AbortController()
  const timeout = window.setTimeout(
    () => controller.abort(),
    operation === 'propose' ? 90000 : 30000,
  )
  try {
    const response = await fetch(`/api/ai/${operation}`, {
      method: 'POST',
      mode: 'same-origin',
      redirect: 'error',
      cache: 'no-store',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      signal: controller.signal,
    })
    const payload = await response.json()
    if (!response.ok) throw payload
    return payload
  } finally {
    window.clearTimeout(timeout)
  }
}

async function write<T>(id: string, command: () => Promise<T>) {
  const result = await mutate(command, { id, errorNotice: false })
  if (!result.ok) throw new Error('busy')
  return result.value
}

export async function previewRules() {
  const context = await request<RuleContext>('preview', {})
  if (
    !context.profileId ||
    !context.revision ||
    !Array.isArray(context.providers) ||
    !Array.isArray(context.targets) ||
    !Array.isArray(context.nodes) ||
    !Number.isSafeInteger(context.ruleCount)
  )
    throw new Error('preview')
  return context
}

export async function proposeRules(input: PlanInput, ruleCount: number) {
  const plan = await request<RulePlan>('propose', input)
  const { diff, rules } = plan
  if (
    !plan.proposalId ||
    plan.profileId !== input.profileId ||
    plan.revision !== input.revision ||
    !Array.isArray(rules) ||
    !rules.length ||
    !Array.isArray(plan.warnings) ||
    diff?.position !== 'prepend' ||
    diff.beforeCount !== ruleCount ||
    diff.afterCount !== ruleCount + rules.length ||
    !Array.isArray(diff.added) ||
    diff.added.length !== rules.length ||
    rules.some(
      ({ kind, value, target }, i) =>
        diff.added[i] !== [kind, value, target].join(','),
    )
  ) {
    throw Object.assign(new Error('rules'), { code: 'invalid_proposal' })
  }
  return plan
}

export async function applyRules({
  profileId,
  revision,
  proposalId,
}: RulePlan) {
  const saved = await write(`save-profile-file:${profileId}`, () =>
    request<Omit<RuleReceipt, 'profileId'>>('apply', {
      profileId,
      revision,
      proposalId,
    }),
  )
  if (!saved.revision || !saved.rollbackId) throw new Error('apply')
  return { profileId, revision: saved.revision, rollbackId: saved.rollbackId }
}

export async function rollbackRules({
  profileId,
  revision,
  rollbackId,
}: RuleReceipt) {
  const saved = await write(`save-profile-file:${profileId}`, () =>
    request<{ revision: string }>('rollback', {
      profileId,
      revision,
      rollbackId,
    }),
  )
  if (!saved.revision) throw new Error('rollback')
}

export function configureRuleProvider(input: ProviderInput) {
  if (isWebRules()) throw new Error('desktop only')
  return write('ai-configure-provider', () =>
    invoke<Provider>('ai_configure_provider', { request: input }),
  )
}

export interface ChatAccount {
  accountId: string
  label: string
  connected: boolean
}

export interface ChatModels {
  accountId: string
  label: string
  models: { slug: string; displayName: string }[]
  firstUse: boolean
}

const chatOperation = <T>(
  op: 'connect' | 'models' | 'select' | 'disconnect',
  args: Record<string, string | null>,
) => {
  if (isWebRules()) throw new Error('desktop only')
  return write('ai-chatgpt-account', () => invoke<T>(`ai_chatgpt_${op}`, args))
}

export const chatAccounts = () => invoke<ChatAccount[]>('ai_chatgpt_accounts')
export const connectChat = (accountId: string | null) =>
  chatOperation<ChatModels>('connect', { accountId })
export const chatModels = (accountId: string) =>
  chatOperation<ChatModels>('models', { accountId })
export const selectChat = (accountId: string, model: string) =>
  chatOperation<Provider>('select', { accountId, model })
export const disconnectChat = (accountId: string) =>
  chatOperation<void>('disconnect', { accountId })
