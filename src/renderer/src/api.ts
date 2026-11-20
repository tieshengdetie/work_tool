import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { AppState, DesktopAPI, Result } from '../../shared/types'

export const initialState: AppState = {
  version: '0.1.63', platform: 'preview', preferences: { shortcut: 'CommandOrControl+Shift+Space', floating: true },
  database: null, pluginDatabases: {}, storedConnections: [], status: { connected: false, message: '尚未配置应用数据库' }
}
async function call<T>(command: string, args?: Record<string, unknown>): Promise<Result<T>> {
  if (!isTauri()) return { ok: false, error: '请在桌面应用中使用此功能；浏览器仅供界面预览' }
  try { return { ok: true, data: await invoke<T>(command, args) } }
  catch (error) { return { ok: false, error: typeof error === 'string' ? error : '操作失败，请重试' } }
}
function subscribe<T>(name: string, callback: (payload: T) => void): () => void {
  let disposed = false
  let unlisten: (() => void) | undefined
  if (isTauri()) void listen<T>(name, event => callback(event.payload)).then(stop => {
    if (disposed) stop(); else unlisten = stop
  }).catch(() => {})
  return () => { disposed = true; unlisten?.() }
}
export const desktop: DesktopAPI = {
  authenticatorSnapshot: () => call('authenticator_snapshot'),
  authenticatorAdd: input => call('authenticator_add', { input }),
  authenticatorImportUri: uri => call('authenticator_import_uri', { uri }),
  authenticatorImportQr: source => call('authenticator_import_qr', { source }),
  authenticatorCancelMigration: () => call('authenticator_cancel_migration'),
  authenticatorUpdate: input => call('authenticator_update', { input }),
  authenticatorDelete: id => call('authenticator_delete', { id }),
  authenticatorCopy: id => call('authenticator_copy', { id }),
  authenticatorBackup: password => call('authenticator_backup', { password }),
  authenticatorRestore: (password, replaceExisting = false) => call('authenticator_restore', { password, replaceExisting }),
  onAuthenticatorChanged: callback => subscribe('authenticator:changed', callback),
  calendarUpdateSchedule: (date, expected, event) => call('calendar_update_schedule', { date, expected, event }),
  machineJudge: (host, requestJson) => call('machine_judge', { host, requestJson }),
  state: () => isTauri() ? call('app_state') : Promise.resolve({ ok: true, data: initialState }),
  launcherState: () => isTauri() ? call('launcher_state') : Promise.resolve({ ok: true, data: { connected: false, favorites: [], recent: [] } }),
  launchApplication: (id, text) => call('launch_application', { id, text }),
  takeJsonInput: () => call('take_json_input'),
  testDatabase: (scope, input) => call('test_database', { scope, input }),
  saveDatabase: (scope, input) => call('save_database', { scope, input }),
  removeDatabase: scope => call('remove_database', { scope }),
  reconnect: () => call('reconnect'),
  shared: () => call('shared_state'),
  favorite: (id, value) => call('favorite', { id, value }),
  record: id => call('record', { id }),
  pluginGet: (id, key) => call('plugin_get', { id, key }),
  pluginSet: (id, key, value) => call('plugin_set', { id, key, value }),
  pluginQuery: (id, sql) => call('plugin_query', { id, sql }),
  pluginConnection: (id, environment = 'test') => call('plugin_connection', { id, environment }),
  questionQuery: (questionId, scanReqId, target, environment = 'test', method = 'api') => call('question_query', { questionId, scanReqId, target, environment, method }),
  studentApiProfile: (environment = 'test') => call('student_api_profile', { environment }),
  saveStudentApi: (input, environment = 'test') => call('save_student_api', { input, environment }),
  studentImageQuery: (scanReqId, homeworkId, environment = 'test') => call('student_image_query', { scanReqId, homeworkId, environment }),
  taskBaseInfo: (taskId, environment = 'test') => call('task_base_info', { taskId, environment }),
  taskGradeDetail: (taskId, classId, classType, studentName, environment = 'test') => call('task_grade_detail', { taskId, classId, classType, studentName, environment }),
  taskResources: (taskId, studentId, environment = 'test') => call('task_resources', { taskId, studentId, environment }),
  taskStudyReport: (taskId, studentId, resourceId, environment = 'test') => call('task_study_report', { taskId, studentId, resourceId, environment }),
  readClipboard: () => call('read_clipboard'),
  savePreferences: value => call('save_preferences', { value }),
  setShortcutRecording: active => call('set_shortcut_recording', { active }),
  onShortcutCaptured: callback => subscribe<string>('shortcut:captured', callback),
  openPlugin: id => call('open_plugin', { id }),
  hide: () => call('hide_window'),
  windowActivity: () => call('window_activity'),
  launcherReady: () => call('launcher_ready'),
  onWindowActivity: callback => subscribe<boolean>('window:activity', callback),
  togglePanel: () => call('toggle_panel'),
  dragStart: () => call('drag_start'),
  dragEnd: () => call('drag_end'),
  onNavigate: callback => subscribe<string>('app:navigate', callback),
  onChanged: callback => subscribe('app:changed', callback),
  onNotice: callback => subscribe<string>('app:notice', callback),
  onLauncherShown: callback => subscribe('launcher:shown', callback),
  onPluginActivated: callback => subscribe<string>('plugin:activated', callback)
}
export function unwrap<T>(result: Result<T>): T { if (!result.ok) throw new Error(result.error); return result.data }
