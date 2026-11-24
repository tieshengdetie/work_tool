import type { StudentApiInput } from '../../src/shared/types'

type CurlCredentials = { ok: true; input: StudentApiInput } | { ok: false; error: string }

// 仅分词读取参数；保留引号中的完整请求头值，兼容浏览器复制的三种 shell 格式。
function curlWords(source: string): string[] {
  const text = source.replace(/\r\n?/g, '\n').replace(/[\\^`][ \t]*\n/g, '')
    .replace(/\^\\\^"/g, '\\"').replace(/\^"/g, '"')
  const words: string[] = []
  let word = '', quote = '', started = false, ansi = false
  const finish = (): void => { if (started) words.push(word); word = ''; started = false }
  for (let i = 0; i < text.length; i += 1) {
    const char = text[i], next = text[i + 1]
    if (!quote && /\s/.test(char)) { finish(); continue }
    if (!quote && /[;&|]/.test(char)) throw new Error('请只粘贴一段完整的 cURL 请求。')
    started = true
    if (!quote && char === '$' && next === "'") { quote = "'"; ansi = true; i += 1; continue }
    if (!quote && (char === "'" || char === '"')) { quote = char; continue }
    if (char === quote) { quote = ''; ansi = false; continue }
    if (char === '\\' && (quote !== "'" || ansi)) {
      if (next === undefined) throw new Error('cURL 请求末尾不完整，请重新复制。')
      if (ansi) {
        const escapes: Record<string, string> = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f', v: '\v' }
        if (next === 'x' && /^[\da-f]{2}$/i.test(text.slice(i + 2, i + 4))) {
          word += String.fromCharCode(parseInt(text.slice(i + 2, i + 4), 16)); i += 3
        } else { word += escapes[next] ?? next; i += 1 }
      } else if (!quote || /["\\$`]/.test(next)) { word += next; i += 1 }
      else word += char
      continue
    }
    if ((char === '`' || char === '^') && quote !== "'" && next !== undefined) { word += next; i += 1; continue }
    word += char
  }
  if (quote) throw new Error('cURL 请求的引号不完整，请重新复制。')
  finish()
  return words
}

export function extractCurlCredentials(text: string): CurlCredentials {
  if (!text.trim()) return { ok: false, error: '请粘贴 cURL 请求。' }
  if (text.length > 262144) return { ok: false, error: 'cURL 请求过长，请保留请求地址和请求头后重试。' }
  let words: string[]
  try { words = curlWords(text) }
  catch (reason) { return { ok: false, error: (reason as Error).message } }
  if (!/(?:^|[/\\])curl(?:\.exe)?$/i.test(words[0] ?? '')) return { ok: false, error: '请粘贴以 curl 或 curl.exe 开头的完整请求。' }
  const headers: Record<string, string> = {}
  const names = ['token', 'user_id', 'user_type', 'platform']
  const valueOptions = new Set(['--data', '--data-raw', '--data-binary', '--data-urlencode', '--data-ascii', '--json', '-d', '--url', '-X', '--request', '-u', '--user', '-o', '--output', '-A', '--user-agent', '-b', '--cookie', '-e', '--referer', '-F', '--form', '--form-string', '-w', '--write-out', '--config', '-K'])
  for (let i = 1; i < words.length; i += 1) {
    const arg = words[i]
    let header: string | undefined
    if (arg === '-H' || arg === '--header') header = words[++i]
    else if (arg.startsWith('--header=')) header = arg.slice(9)
    else if (arg.startsWith('-H') && arg.length > 2) header = arg.slice(2)
    else { if (valueOptions.has(arg)) i += 1; continue }
    if (header === undefined) return { ok: false, error: 'cURL 请求的 -H / --header 后缺少请求头。' }
    const colon = header.indexOf(':')
    if (colon < 0) continue
    const name = header.slice(0, colon).trim().toLowerCase(), value = header.slice(colon + 1).trim()
    if (!names.includes(name)) continue
    if (/[\r\n\0]/.test(header)) return { ok: false, error: `${name} 包含非法换行或控制字符，请检查请求头。` }
    if (Object.hasOwn(headers, name) && headers[name] !== value) return { ok: false, error: `${name} 存在多个不同值，请保留一个后重试。` }
    headers[name] = value
  }
  const missing = names.filter(name => !headers[name])
  if (missing.length) return { ok: false, error: `缺少请求头：${missing.join('、')}。请补全 cURL，或切换到手动填写。` }
  for (const [name, limit] of [['user_id', 32], ['user_type', 10], ['platform', 10]] as const) {
    if (!new RegExp(`^\\d{1,${limit}}$`).test(headers[name])) return { ok: false, error: `${name} 必须是 1～${limit} 位数字。` }
  }
  if (!/^[\x21-\x7e]{1,16000}$/.test(headers.token)) return { ok: false, error: 'token 格式不正确，请检查请求头。' }
  return { ok: true, input: { token: headers.token, userId: headers.user_id, userType: headers.user_type, platform: headers.platform } }
}
