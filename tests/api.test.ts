import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => true), listen: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke, isTauri: mocks.isTauri }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
import { desktop, initialState } from '../src/renderer/src/api'

beforeEach(() => { vi.resetAllMocks(); mocks.isTauri.mockReturnValue(true) })
describe('Tauri 界面桥接', () => {
  it('日程修改传递原记录，以便后端检查并发编辑冲突', async () => {
    mocks.invoke.mockResolvedValue([])
    const expected = { id: 'schedule-1', date: '2026-11-13', title: '会议', time: '', endTime: '', notes: '' }
    const event = { ...expected, title: '更新会议' }
    await desktop.calendarUpdateSchedule(expected.date, expected, event)
    expect(mocks.invoke).toHaveBeenCalledWith('calendar_update_schedule', { date: expected.date, expected, event })
  })
  it('public 批改只传入 host 和原始请求，不传入认证信息', async () => {
    mocks.invoke.mockResolvedValue({ code: 10000, data: { judges: [] } })
    const body = '{"student_id":18446744073709551615}'
    await desktop.machineJudge('http://localhost:8993', body)
    expect(mocks.invoke).toHaveBeenCalledWith('machine_judge', { host: 'http://localhost:8993', requestJson: body })
  })
  it('浏览器预览不模拟持久化成功', async () => {
    mocks.isTauri.mockReturnValue(false)
    expect(await desktop.state()).toEqual({ ok: true, data: initialState })
    expect((await desktop.pluginSet('workspace-check', 'settings', {})).ok).toBe(false)
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
  it('连接配置仅传给对应的受控 Rust 命令', async () => {
    mocks.invoke.mockResolvedValue('连接成功')
    const input = { host: 'localhost', port: 3306, user: 'user', database: 'db', tls: true }
    expect(await desktop.testDatabase('app', input)).toEqual({ ok: true, data: '连接成功' })
    expect(mocks.invoke).toHaveBeenCalledWith('test_database', { scope: 'app', input })
  })
  it('Rust 错误能显示给用户', async () => {
    mocks.invoke.mockRejectedValue('数据库连接失败')
    expect(await desktop.reconnect()).toEqual({ ok: false, error: '数据库连接失败' })
  })
  it('不把未识别的异常对象暴露给界面', async () => {
    mocks.invoke.mockRejectedValue({ password: 'secret', connection: 'private' })
    expect(await desktop.reconnect()).toEqual({ ok: false, error: '操作失败，请重试' })
  })
  it('监听器异步注册完成前卸载，也会正确取消监听', async () => {
    let resolve!: (stop: () => void) => void
    mocks.listen.mockReturnValue(new Promise<() => void>(done => { resolve = done }))
    const stop = vi.fn()
    const dispose = desktop.onChanged(vi.fn())
    dispose(); resolve(stop)
    await Promise.resolve()
    expect(stop).toHaveBeenCalledOnce()
  })
  it('外部查询和插件数据写入使用不同命令', async () => {
    mocks.invoke.mockResolvedValue([])
    await desktop.pluginQuery('workspace-check', 'SELECT 1')
    await desktop.pluginSet('workspace-check', 'last-result', { rows: [] })
    expect(mocks.invoke).toHaveBeenNthCalledWith(1, 'plugin_query', { id: 'workspace-check', sql: 'SELECT 1' })
    expect(mocks.invoke).toHaveBeenNthCalledWith(2, 'plugin_set', { id: 'workspace-check', key: 'last-result', value: { rows: [] } })
  })
  it('题目查询会把目标数据表传给 Rust', async () => {
    mocks.invoke.mockResolvedValue({ questionId: '1', scanReqId: '2', processed: [], judge: [] })
    await desktop.questionQuery('1', '2', 'judge')
    expect(mocks.invoke).toHaveBeenCalledWith('question_query', { questionId: '1', scanReqId: '2', target: 'judge', environment: 'test', method: 'api' })
  })
  it('图片查询只把动态编号传给 Rust，不从页面传入请求地址或令牌', async () => {
    mocks.invoke.mockResolvedValue({ code: 10000, data: {} })
    await desktop.studentImageQuery('411546849004505', '111014')
    expect(mocks.invoke).toHaveBeenCalledWith('student_image_query', { scanReqId: '411546849004505', homeworkId: '111014', environment: 'test' })
  })
  it('数据库查询、图片查询和认证设置明确传递正式环境', async () => {
    mocks.invoke.mockResolvedValue(null)
    const input = { token: 'dummy-token', userId: '123', userType: '100', platform: '7' }
    await desktop.pluginConnection('question-lookup', 'production')
    await desktop.questionQuery('1', '2', 'both', 'production')
    await desktop.studentApiProfile('production')
    await desktop.saveStudentApi(input, 'production')
    await desktop.studentImageQuery('2', '3', 'production')
    expect(mocks.invoke.mock.calls).toEqual([
      ['plugin_connection', { id: 'question-lookup', environment: 'production' }],
      ['question_query', { questionId: '1', scanReqId: '2', target: 'both', environment: 'production', method: 'api' }],
      ['student_api_profile', { environment: 'production' }],
      ['save_student_api', { input, environment: 'production' }],
      ['student_image_query', { scanReqId: '2', homeworkId: '3', environment: 'production' }],
    ])
  })
  it('题目查询可切换到旧数据库方式', async () => {
    mocks.invoke.mockResolvedValue({ questionId: '1', scanReqId: null, processed: [], judge: [] })
    await desktop.questionQuery('1', undefined, 'processed', 'test', 'database')
    expect(mocks.invoke).toHaveBeenCalledWith('question_query', { questionId: '1', scanReqId: undefined, target: 'processed', environment: 'test', method: 'database' })
  })
})
