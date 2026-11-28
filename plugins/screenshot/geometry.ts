export interface Point { x: number; y: number }
export interface Size { width: number; height: number }
export interface Rect extends Point, Size {}

const clamp = (value: number, max: number, min = 0) => Math.max(min, Math.min(max, value))

export function pixelPoint(client: Point, viewport: Rect, image: Size): Point {
  return {
    x: clamp(Math.round((client.x - viewport.x) * image.width / viewport.width), image.width),
    y: clamp(Math.round((client.y - viewport.y) * image.height / viewport.height), image.height),
  }
}

export function rectangle(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x), height: Math.abs(a.y - b.y) }
}

export function contains(rect: Rect, point: Point): boolean {
  return point.x >= rect.x && point.y >= rect.y && point.x <= rect.x + rect.width && point.y <= rect.y + rect.height
}

export function windowAt(windows: readonly Rect[], point: Point, image: Size): Rect {
  return windows.find(rect => point.x >= rect.x && point.x < rect.x + rect.width &&
    point.y >= rect.y && point.y < rect.y + rect.height) ?? { x: 0, y: 0, ...image }
}

export function moveRect(rect: Rect, delta: Point, image: Size): Rect {
  return { ...rect, x: clamp(rect.x + delta.x, image.width - rect.width), y: clamp(rect.y + delta.y, image.height - rect.height) }
}

export type Handle = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w'
export function resizeRect(rect: Rect, handle: Handle, point: Point, image: Size): Rect {
  let left = rect.x, right = rect.x + rect.width, top = rect.y, bottom = rect.y + rect.height
  if (handle.includes('w')) left = clamp(point.x, right - 1)
  if (handle.includes('e')) right = clamp(point.x, image.width, left + 1)
  if (handle.includes('n')) top = clamp(point.y, bottom - 1)
  if (handle.includes('s')) bottom = clamp(point.y, image.height, top + 1)
  return rectangle({ x: left, y: top }, { x: right, y: bottom })
}

export function insideRect(point: Point, rect: Rect): Point {
  return { x: clamp(point.x, rect.x + rect.width, rect.x), y: clamp(point.y, rect.y + rect.height, rect.y) }
}
