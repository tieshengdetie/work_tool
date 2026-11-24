import { createDesktop } from '../../src/shared/client'
import type { Result } from '../../src/shared/types'
import { activation, request, subscribe } from './index'
export { unwrap } from './index'

let consumed = false
const operations: Record<string, string> = {
  plugin_get: 'storage.get', plugin_set: 'storage.set', plugin_query: 'database.query',
  plugin_connection: 'database.connection', test_database: 'database.test', save_database: 'database.save',
  remove_database: 'database.remove', read_clipboard: 'clipboard.read', window_activity: 'workspace.activity',
  open_plugin: 'workspace.detach', record: 'workspace.record'
}
async function call<T>(command: string, args?: Record<string, unknown>): Promise<Result<T>> {
  if (command === 'take_json_input') {
    if (consumed) return { ok: true, data: null as T }
    consumed = true
    return { ok: true, data: (await activation()).input as T }
  }
  if (command === 'record') return { ok: true, data: undefined as T }
  return request(operations[command] ?? `native.${command}`, args)
}
export const desktop = createDesktop(call, subscribe, () => true)
