import { createDesktop } from '../../src/shared/client'
import type { Result } from '../../src/shared/types'
import { request, subscribe } from './index'
export { unwrap } from './index'

const operations: Record<string, string> = {
  plugin_get: 'storage.get', plugin_set: 'storage.set',
  read_clipboard: 'clipboard.read', window_activity: 'workspace.activity',
  open_plugin: 'workspace.detach'
}
function call<T>(command: string, args?: Record<string, unknown>): Promise<Result<T>> {
  return request(operations[command] ?? `native.${command}`, args)
}
export const desktop = createDesktop(call, subscribe, () => true)
