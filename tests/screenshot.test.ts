import { describe, expect, it } from 'vitest'
import { History, type Annotation } from '../plugins/screenshot/annotations'
import { moveRect, pixelPoint, rectangle, resizeRect, windowAt } from '../plugins/screenshot/geometry'

describe('screenshot coordinates', () => {
  it('previews the topmost window and falls back to the monitor over empty desktop', () => {
    const monitor = { width: 1920, height: 1080 }
    const front = { x: 80, y: 140, width: 100, height: 100 }
    const back = { x: 40, y: 60, width: 400, height: 400 }
    expect(windowAt([front, back], { x: 100, y: 160 }, monitor)).toEqual(front)
    expect(windowAt([front, back], { x: 180, y: 160 }, monitor)).toEqual(back)
    expect(windowAt([front, back], { x: 800, y: 600 }, monitor)).toEqual({ x: 0, y: 0, ...monitor })
  })

  it('maps a scaled viewport with a negative origin to image pixels', () => {
    const viewport = { x: -1280, y: 40, width: 1280, height: 720 }
    const image = { width: 1920, height: 1080 }
    expect(pixelPoint({ x: -1279, y: 41 }, viewport, image)).toEqual({ x: 2, y: 2 })
    expect(pixelPoint({ x: -2000, y: 900 }, viewport, image)).toEqual({ x: 0, y: 1080 })
    const start = pixelPoint({ x: -1200, y: 60 }, viewport, image)
    const end = pixelPoint({ x: -700, y: 460 }, viewport, image)
    expect(rectangle(end, start)).toEqual({ x: 120, y: 30, width: 750, height: 600 })
  })

  it('nudges by one pixel and clamps movement and resizing to the frame', () => {
    const image = { width: 200, height: 100 }
    const rect = { x: 30, y: 25, width: 40, height: 30 }
    expect(moveRect(rect, { x: 1, y: -1 }, image)).toEqual({ ...rect, x: 31, y: 24 })
    expect(moveRect(rect, { x: -100, y: 100 }, image)).toEqual({ ...rect, x: 0, y: 70 })
    expect(resizeRect(rect, 'se', { x: 300, y: 200 }, image)).toEqual({ x: 30, y: 25, width: 170, height: 75 })
    expect(resizeRect(rect, 'nw', { x: 81, y: 70 }, image)).toEqual({ x: 69, y: 54, width: 1, height: 1 })
  })
})

describe('screenshot annotations', () => {
  it('restores ordering and drops redo history after a new edit', () => {
    const history = new History()
    const cover: Annotation = { kind: 'cover', start: { x: 0, y: 0 }, end: { x: 4, y: 4 }, color: '#fff', width: 3 }
    const text: Annotation = { kind: 'text', text: '确认', start: { x: 10, y: 10 }, color: '#fff', size: 16 }
    history.add(cover)
    history.add(text)
    history.undo()
    history.undo()
    history.redo()
    expect(history.items).toEqual([cover])
    history.redo()
    expect(history.items).toEqual([cover, text])
    history.undo()
    history.add({ ...text, text: '完成' })
    history.redo()
    expect(history.items).toEqual([cover, { ...text, text: '完成' }])
    history.clear()
    expect(history.items).toEqual([])
    expect(history.redoItems).toEqual([])
  })
})
