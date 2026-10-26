import { ref, watch } from 'vue'
import type { QueryEnvironment } from '../../shared/types'

const storageKey = 'worktool.question-lookup.environment'
function savedEnvironment(): QueryEnvironment {
  try { return localStorage.getItem(storageKey) === 'production' ? 'production' : 'test' }
  catch { return 'test' }
}
export const queryEnvironment = ref<QueryEnvironment>(savedEnvironment())
watch(queryEnvironment, value => {
  try { localStorage.setItem(storageKey, value) } catch { /* 偏好存储不可用时仍可切换 */ }
}, { flush: 'sync' })
export const environmentLabel = (environment: QueryEnvironment): string => environment === 'production' ? '正式环境' : '测试环境'
export const questionDatabaseScope = (environment: QueryEnvironment): string => environment === 'production' ? 'plugin:question-lookup:production' : 'plugin:question-lookup'
