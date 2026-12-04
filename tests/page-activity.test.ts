import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope } from 'vue'

const mocks = vi.hoisted(() => ({ listener: undefined as undefined | ((active: boolean) => void), state: vi.fn(), stop: vi.fn() }))
vi.mock('../plugins/sdk/desktop', () => ({ desktop: {
  windowActivity: mocks.state,
  onWindowActivity: (listener: (active: boolean) => void) => { mocks.listener = listener; return mocks.stop },
} }))
import { installPageActivity, pageActive, useActiveInterval } from '../plugins/sdk/page-activity'

beforeEach(() => {
  vi.useFakeTimers(); vi.clearAllMocks()
  vi.stubGlobal('document', Object.assign(new EventTarget(), { hidden: false }))
  mocks.state.mockResolvedValue({ ok: true, data: true })
})
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals() })

describe('页面与窗口活动生命周期', () => {
  it('隐藏和切到后台停止计时，恢复立即更新，卸载后无计时器', async () => {
    const dispose = await installPageActivity(), scope = effectScope(), tick = vi.fn()
    scope.run(() => useActiveInterval(tick, 250))
    expect(tick).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(500)
    expect(tick).toHaveBeenCalledTimes(3)
    mocks.listener!(false)
    vi.advanceTimersByTime(30_000)
    expect(tick).toHaveBeenCalledTimes(3)
    expect(vi.getTimerCount()).toBe(0)
    mocks.listener!(true)
    expect(tick).toHaveBeenCalledTimes(4)
    scope.stop(); dispose()
    vi.advanceTimersByTime(30_000)
    expect(tick).toHaveBeenCalledTimes(4)
    expect(vi.getTimerCount()).toBe(0)
    expect(mocks.stop).toHaveBeenCalledOnce()
  })
  it('隐藏文档即使收到焦点事件也不刷新', async () => {
    const dispose = await installPageActivity(), scope = effectScope(), tick = vi.fn()
    scope.run(() => useActiveInterval(tick, 1000))
    Object.defineProperty(document, 'hidden', { value: true, configurable: true })
    document.dispatchEvent(new Event('visibilitychange'))
    mocks.listener!(true)
    vi.advanceTimersByTime(30_000)
    expect(tick).toHaveBeenCalledOnce()
    expect(pageActive.value).toBe(false)
    Object.defineProperty(document, 'hidden', { value: false, configurable: true })
    document.dispatchEvent(new Event('visibilitychange'))
    expect(tick).toHaveBeenCalledTimes(2)
    scope.stop(); dispose()
  })
  it('迟到的初始状态不会覆盖最新窗口隐藏事件', async () => {
    let resolve!: (result: unknown) => void
    mocks.state.mockReturnValue(new Promise(done => { resolve = done }))
    const pending = installPageActivity()
    mocks.listener!(false)
    resolve({ ok: true, data: true })
    const dispose = await pending
    expect(pageActive.value).toBe(false)
    dispose()
  })
})
