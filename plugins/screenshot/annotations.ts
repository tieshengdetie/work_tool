import { rectangle, type Point, type Rect } from './geometry'

type Shape = 'rectangle' | 'arrow' | 'cover'
export type Tool = Shape | 'text'
export type Annotation =
  | { kind: Shape; start: Point; end: Point; color: string; width: number }
  | { kind: 'text'; start: Point; text: string; color: string; size: number }

export class History {
  items: Annotation[] = []
  redoItems: Annotation[] = []

  add(item: Annotation) {
    this.items.push(item)
    this.redoItems = []
  }
  undo() {
    const item = this.items.pop()
    if (item) this.redoItems.push(item)
  }
  redo() {
    const item = this.redoItems.pop()
    if (item) this.items.push(item)
  }
  clear() {
    this.items = []
    this.redoItems = []
  }
}

export const textFont = 'system-ui, sans-serif'

export function drawAnnotation(context: CanvasRenderingContext2D, annotation: Annotation) {
  context.strokeStyle = annotation.color
  context.fillStyle = annotation.kind === 'cover' ? '#111314' : annotation.color
  const { start } = annotation
  if (annotation.kind === 'text') {
    context.font = `600 ${annotation.size}px ${textFont}`
    context.textBaseline = 'top'
    annotation.text.split('\n').forEach((line, index) => {
      context.fillText(line, start.x, start.y + index * annotation.size * 1.22)
    })
    return
  }
  const { end, width } = annotation
  const rect = rectangle(start, end)
  if (annotation.kind === 'cover') {
    context.fillRect(rect.x, rect.y, rect.width, rect.height)
    return
  }
  context.lineWidth = width
  context.lineJoin = 'round'
  context.lineCap = 'round'
  if (annotation.kind === 'rectangle') {
    context.strokeRect(rect.x, rect.y, rect.width, rect.height)
    return
  }
  const dx = end.x - start.x, dy = end.y - start.y
  const length = Math.hypot(dx, dy)
  if (length === 0) return
  const head = Math.min(length * 0.65, Math.max(10, width * 4))
  const base = { x: end.x - dx / length * head, y: end.y - dy / length * head }
  const side = { x: -dy / length * head * 0.45, y: dx / length * head * 0.45 }
  context.beginPath()
  context.moveTo(start.x, start.y)
  context.lineTo(base.x, base.y)
  context.stroke()
  context.beginPath()
  context.moveTo(end.x, end.y)
  context.lineTo(base.x + side.x, base.y + side.y)
  context.lineTo(base.x - side.x, base.y - side.y)
  context.closePath()
  context.fill()
}

export async function compose(image: CanvasImageSource, crop: Rect, annotations: Annotation[]): Promise<ArrayBuffer> {
  const canvas = document.createElement('canvas')
  canvas.width = crop.width
  canvas.height = crop.height
  const context = canvas.getContext('2d', { alpha: false })
  if (!context) throw new Error('无法创建截图画布')
  try {
    context.drawImage(image, crop.x, crop.y, crop.width, crop.height, 0, 0, crop.width, crop.height)
    context.translate(-crop.x, -crop.y)
    annotations.forEach(item => drawAnnotation(context, item))
    const blob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(result => result ? resolve(result) : reject(new Error('无法生成 PNG 图像')), 'image/png')
    })
    return await blob.arrayBuffer()
  } finally {
    canvas.width = canvas.height = 1
  }
}
