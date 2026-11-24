import { ref, watch } from 'vue'
import type { QueryEnvironment } from '../../src/shared/types'

import { activation, storage } from '../sdk'

const storageKey = 'query-environment'
export const queryEnvironment = ref<QueryEnvironment>('test')
export async function loadEnvironment(): Promise<void> {
  const { legacyEnvironment } = await activation()
  const saved = await storage.get<QueryEnvironment>(storageKey)
  const initial = saved.ok && saved.data ? saved.data : legacyEnvironment
  queryEnvironment.value = initial === 'production' ? 'production' : 'test'
  if (saved.ok && saved.data === null && legacyEnvironment) await storage.compareAndSet(storageKey, null, queryEnvironment.value)
  watch(queryEnvironment, value => { void storage.set(storageKey, value) }, { flush: 'sync' })
}
export const environmentLabel = (environment: QueryEnvironment): string => environment === 'production' ? '正式环境' : '测试环境'
export const questionDatabaseScope = (environment: QueryEnvironment): string => environment === 'production' ? 'plugin:question-lookup:production' : 'plugin:question-lookup'
