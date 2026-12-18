import type { Result } from '../../src/shared/types'

export interface Activation { feature: string; input: string | null; legacyEnvironment?: string }
let connect: (value: { port: MessagePort; activation: Activation }) => void
const connection = new Promise<{ port: MessagePort; activation: Activation }>(resolve => { connect = resolve })
const callbacks = new Map<number, (result: Result<unknown>) => void>()
const listeners = new Map<string, Set<(payload: unknown) => void>>()
let sequence = 0

function applyTheme(value: unknown) {
  document.documentElement.dataset.theme = value === 'dark' ? 'dark' : 'light'
}

function attach(event: MessageEvent): void {
  if (event.source !== parent || event.data?.type !== 'worktool:connect' || event.data.version !== 1 || !event.ports[0]) return
  window.removeEventListener('message', attach)
  applyTheme(event.data.theme)
  const port = event.ports[0]
  port.onmessage = ({ data }) => {
    if (typeof data?.id === 'number') {
      callbacks.get(data.id)?.(data.result)
    } else if (typeof data?.event === 'string') {
      if (data.event === 'app:theme') applyTheme(data.payload)
      listeners.get(data.event)?.forEach(callback => callback(data.payload))
    }
  }
  connect({ port, activation: event.data.activation })
  port.postMessage({ type: 'worktool:ready' })
}
window.addEventListener('message', attach)
if (window !== parent) parent.postMessage({ type: 'worktool:hello', version: 1 }, '*')

export async function activation(): Promise<Activation> { return (await connection).activation }
export async function request<T>(operation: string, args: Record<string, unknown> = {}, bytes?: ArrayBuffer): Promise<Result<T>> {
  const { port } = await connection
  const id = ++sequence
  return new Promise(resolve => {
    const finish = (result: Result<unknown>) => {
      clearTimeout(timeout)
      callbacks.delete(id)
      resolve(result as Result<T>)
    }
    const timeout = setTimeout(() => finish({ ok: false, error: '宿主响应超时' }), 195_000)
    callbacks.set(id, finish)
    try { port.postMessage({ id, operation, args, bytes }, bytes ? [bytes] : []) }
    catch { finish({ ok: false, error: '请求无法传送给宿主' }) }
  })
}
export function subscribe<T>(event: string, callback: (payload: T) => void): () => void {
  const group = listeners.get(event) ?? new Set()
  const listener = callback as (payload: unknown) => void
  group.add(listener)
  listeners.set(event, group)
  return () => { group.delete(listener) }
}
export function unwrap<T>(result: Result<T>): T {
  if (!result.ok) throw new Error(result.error)
  return result.data
}
export const storage = {
  get: <T>(key: string) => request<T | null>('storage.get', { key }),
  set: (key: string, value: unknown) => request<void>('storage.set', { key, value }),
  compareAndSet: (key: string, expected: unknown, value: unknown) => request<boolean>('storage.compareAndSet', { key, expected, value }),
}
export const clipboard = {
  read: () => request<string>('clipboard.read'),
  write: (text: string) => request<void>('clipboard.write', { text }),
}
export const workspace = {
  dirty: (dirty: boolean) => request<void>('workspace.dirty', { dirty }),
  appearance: () => request<boolean>('workspace.activity'),
  back: () => request<void>('workspace.back'),
}

export const files = { pickText: () => request<{ name: string; text: string } | null>('files.pickText') }
export const worker = { call: <T>(method: string, input: unknown) => request<T>('worker.call', { method, input }) }
