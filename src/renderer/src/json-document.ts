export const maxJsonBytes = 1024 * 1024
export class JsonNumber { constructor(readonly raw: string) {} }
const tokenPattern = /"(?:\\[\s\S]|[^"\\])*"|[{}\[\],:]|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?|true|false|null/g
function tokens(text: string): string[] {
  JSON.parse(text.trim())
  return text.trim().match(tokenPattern) ?? []
}
export function isClipboardJson(text: string): boolean {
  const source = text.trim()
  // 自动匹配只接收对象或数组，避免把作业编号等纯数字当作 JSON 文档。
  if ((!source.startsWith('{') && !source.startsWith('[')) || new TextEncoder().encode(text).length > maxJsonBytes) return false
  try { JSON.parse(source); return true } catch { return false }
}
// 只重新排版 token，保留数字、转义和字段顺序，避免大整数经 Number 转换后丢失精度。
export function formatJson(text: string, compact = false): string {
  const parts = tokens(text)
  if (compact) return parts.join('')
  let depth = 0, output = ''
  const newline = () => { output += `\n${'  '.repeat(depth)}` }
  parts.forEach((token, index) => {
    if (token === '{' || token === '[') {
      output += token; depth++
      if (parts[index + 1] !== '}' && parts[index + 1] !== ']') newline()
    } else if (token === '}' || token === ']') {
      depth--
      if (parts[index - 1] !== '{' && parts[index - 1] !== '[') newline()
      output += token
    } else if (token === ',') { output += token; newline() }
    else output += token === ':' ? ': ' : token
  })
  return output
}
export function jsonTreeValue(text: string): unknown {
  const parts = tokens(text)
  let marker = '__worktool_json_number__'
  const strings = parts.filter(token => token.startsWith('"')).map(token => JSON.parse(token) as string)
  while (strings.some(value => value.startsWith(marker))) marker += '_'
  const source = parts.map(token => /^-?\d/.test(token) ? JSON.stringify(marker + token) : token).join('')
  return JSON.parse(source, (_key, value: unknown) => typeof value === 'string' && value.startsWith(marker) ? new JsonNumber(value.slice(marker.length)) : value)
}

/** 将保留大整数字面量的树重新序列化为合法 JSON。 */
export function jsonTreeText(value: unknown): string {
  if (value instanceof JsonNumber) return value.raw
  if (value === null || typeof value === 'boolean' || typeof value === 'number') return JSON.stringify(value)
  if (typeof value === 'string') return JSON.stringify(value)
  if (Array.isArray(value)) return `[${value.map(jsonTreeText).join(',')}]`
  if (value && typeof value === 'object') return `{${Object.entries(value).map(([key, item]) => `${JSON.stringify(key)}:${jsonTreeText(item)}`).join(',')}}`
  return 'null'
}
