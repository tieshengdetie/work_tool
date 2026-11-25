export type DoubleTapKey = 'control' | 'shift' | 'alt' | 'meta'
export interface LocalPreferences { shortcut: string; floating: boolean; position?: { x: number; y: number }; doubleTapKey?: DoubleTapKey | null }
export interface PluginManifest { id: string; name: string; description: string; category: string; icon: string }
export interface HistoryItem { id: number; pluginId: string; action: string; createdAt: string }
export interface SharedState { favorites: string[]; history: HistoryItem[] }
export interface LauncherState { connected: boolean; favorites: string[]; recent: string[] }
export interface CalendarSchedule { id: string; date: string; title: string; time: string; endTime: string; notes: string }
export type QuestionQueryTarget = 'processed' | 'judge' | 'both'
export type QueryEnvironment = 'test' | 'production'
export interface QuestionEndpoints {
  question: string
  studentImage: string
  taskBaseInfo: string
  taskGradeDetail: string
  taskResources: string
  taskStudyReport: string
  machineJudge: string
  authOrigin: string
}
export interface QuestionEndpointSettings { current: QuestionEndpoints; defaults: QuestionEndpoints }
export interface QuestionLookup { questionId: string; scanReqId: string | null; processed: Record<string, unknown>[]; judge: Record<string, unknown>[] }
export interface StudentApiInput { token: string; userId: string; userType: string; platform: string }
export interface StudentApiProfile { configured: boolean; userId: string; userType: string; platform: string }
export interface AppState {
  version: string
  platform: string
  preferences: LocalPreferences
  storageDirectory: string
  legacyDatabase: boolean
}
export type Result<T> = { ok: true; data: T } | { ok: false; error: string }
export interface AuthenticatorInput { issuer: string; account: string; secret: string; algorithm: string; digits: number; period: number }
export interface AuthenticatorUpdate extends Omit<AuthenticatorInput, 'secret'> { id: string; pinned: boolean }
export interface AuthenticatorAccount extends AuthenticatorUpdate { code: string; validUntil: number }
export interface AuthenticatorMigrationProgress { received: number; total: number; missing: number[]; expiresAt: number }
export interface AuthenticatorSnapshot { accounts: AuthenticatorAccount[]; nowMs: number; migration?: AuthenticatorMigrationProgress | null }
export interface AuthenticatorImportReport { added: number; duplicates: number; migration?: AuthenticatorMigrationProgress | null }
export interface DesktopAPI {
  authenticatorSnapshot(): Promise<Result<AuthenticatorSnapshot>>
  authenticatorAdd(input: AuthenticatorInput): Promise<Result<AuthenticatorImportReport>>
  authenticatorImportUri(uri: string): Promise<Result<AuthenticatorImportReport>>
  authenticatorImportQr(source: 'file' | 'clipboard'): Promise<Result<AuthenticatorImportReport | null>>
  authenticatorCancelMigration(): Promise<Result<void>>
  authenticatorUpdate(input: AuthenticatorUpdate): Promise<Result<void>>
  authenticatorDelete(id: string): Promise<Result<void>>
  authenticatorCopy(id: string): Promise<Result<void>>
  authenticatorBackup(password: string): Promise<Result<boolean>>
  authenticatorRestore(password: string, replaceExisting?: boolean): Promise<Result<AuthenticatorImportReport | null>>
  onAuthenticatorChanged(callback: () => void): () => void
  calendarUpdateSchedule(date: string, expected: CalendarSchedule | null, event: CalendarSchedule | null): Promise<Result<CalendarSchedule[]>>
  machineJudge(requestJson: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  state(): Promise<Result<AppState>>
  launcherState(): Promise<Result<LauncherState>>
  launchApplication(id: string, text?: string): Promise<Result<void>>
  takeJsonInput(): Promise<Result<string | null>>
  chooseStorageDirectory(): Promise<Result<boolean>>
  shared(): Promise<Result<SharedState>>
  favorite(id: string, value: boolean): Promise<Result<void>>
  record(id: string): Promise<Result<void>>
  pluginGet(id: string, key: string): Promise<Result<unknown>>
  pluginSet(id: string, key: string, value: unknown): Promise<Result<void>>
  questionEndpointSettings(environment: QueryEnvironment): Promise<Result<QuestionEndpointSettings>>
  saveQuestionEndpoints(environment: QueryEnvironment, input: QuestionEndpoints): Promise<Result<void>>
  questionQuery(questionId: string, scanReqId?: string, target?: QuestionQueryTarget, environment?: QueryEnvironment): Promise<Result<QuestionLookup>>
  studentApiProfile(environment?: QueryEnvironment): Promise<Result<StudentApiProfile>>
  saveStudentApi(input: StudentApiInput, environment?: QueryEnvironment): Promise<Result<void>>
  studentImageQuery(scanReqId: string, homeworkId: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  taskBaseInfo(taskId: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  taskGradeDetail(taskId: string, classId: string, classType: number, studentName: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  taskResources(taskId: string, studentId: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  taskStudyReport(taskId: string, studentId: string, resourceId: string, environment?: QueryEnvironment): Promise<Result<unknown>>
  readClipboard(): Promise<Result<string>>
  savePreferences(value: LocalPreferences): Promise<Result<void>>
  setShortcutRecording(active: boolean): Promise<Result<void>>
  onShortcutCaptured(callback: (shortcut: string) => void): () => void
  openPlugin(id: string): Promise<Result<void>>
  hide(): Promise<Result<void>>
  windowActivity(): Promise<Result<boolean>>
  launcherReady(): Promise<Result<void>>
  onWindowActivity(callback: (active: boolean) => void): () => void
  togglePanel(): Promise<Result<void>>
  dragStart(): Promise<Result<void>>
  dragEnd(): Promise<Result<void>>
  onNavigate(callback: (page: string) => void): () => void
  onChanged(callback: () => void): () => void
  onNotice(callback: (message: string) => void): () => void
  onLauncherShown(callback: () => void): () => void
  onPluginActivated(callback: (id: string) => void): () => void
}
