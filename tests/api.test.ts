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
  it('public 批改只传入环境和原始请求', async () => {
    mocks.invoke.mockResolvedValue({ code: 10000, data: { judges: [] } })
    const body = '{"student_id":18446744073709551615}'
    await desktop.machineJudge(body, 'production')
    expect(mocks.invoke).toHaveBeenCalledWith('machine_judge', { requestJson: body, environment: 'production' })
  })
  it('浏览器预览不模拟持久化成功', async () => {
    mocks.isTauri.mockReturnValue(false)
    expect(await desktop.state()).toEqual({ ok: true, data: initialState })
    expect((await desktop.pluginSet('example-notes', 'settings', {})).ok).toBe(false)
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
  it('按环境保存所有接口地址', async () => {
    const input = {
      question: 'https://api.example.test/question', studentImage: '', taskBaseInfo: '',
      taskGradeDetail: '', taskResources: '', taskStudyReport: '', machineJudge: '', authOrigin: '',
    }
    await desktop.saveQuestionEndpoints('production', input)
    expect(mocks.invoke).toHaveBeenCalledWith('save_question_endpoints', { environment: 'production', input })
  })
  it('Rust 错误能显示给用户', async () => {
    mocks.invoke.mockRejectedValue('无法写入本机配置')
    expect(await desktop.chooseStorageDirectory()).toEqual({ ok: false, error: '无法写入本机配置' })
  })
  it('不把未识别的异常对象暴露给界面', async () => {
    mocks.invoke.mockRejectedValue({ password: 'secret', connection: 'private' })
    expect(await desktop.chooseStorageDirectory()).toEqual({ ok: false, error: '操作失败，请重试' })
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
  it('题目查询会把目标数据表传给 Rust', async () => {
    mocks.invoke.mockResolvedValue({ questionId: '1', scanReqId: '2', processed: [], judge: [] })
    await desktop.questionQuery('1', '2', 'judge')
    expect(mocks.invoke).toHaveBeenCalledWith('question_query', { questionId: '1', scanReqId: '2', target: 'judge', environment: 'test' })
  })
  it('图片查询只把动态编号传给 Rust，不从页面传入请求地址或令牌', async () => {
    mocks.invoke.mockResolvedValue({ code: 10000, data: {} })
    await desktop.studentImageQuery('411546849004505', '111014')
    expect(mocks.invoke).toHaveBeenCalledWith('student_image_query', { scanReqId: '411546849004505', homeworkId: '111014', environment: 'test' })
  })
  it('查询、图片、接口地址和认证设置明确传递正式环境', async () => {
    mocks.invoke.mockResolvedValue(null)
    const input = { token: 'dummy-token', userId: '123', userType: '100', platform: '7' }
    await desktop.questionEndpointSettings('production')
    await desktop.questionQuery('1', '2', 'both', 'production')
    await desktop.studentApiProfile('production')
    await desktop.saveStudentApi(input, 'production')
    await desktop.studentImageQuery('2', '3', 'production')
    expect(mocks.invoke.mock.calls).toEqual([
      ['question_endpoint_settings', { environment: 'production' }],
      ['question_query', { questionId: '1', scanReqId: '2', target: 'both', environment: 'production' }],
      ['student_api_profile', { environment: 'production' }],
      ['save_student_api', { input, environment: 'production' }],
      ['student_image_query', { scanReqId: '2', homeworkId: '3', environment: 'production' }],
    ])
  })
})
