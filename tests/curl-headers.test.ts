import { describe, expect, it } from 'vitest'
import { extractCurlCredentials } from '../plugins/question-lookup/curl-headers'

const input = { token: 'dummy-token:abc==', userId: '18446744073709551615', userType: '100', platform: '7' }
const flags = `-H 'token: ${input.token}' -H 'user_id: ${input.userId}' -H 'user_type: 100' -H 'platform: 7'`

describe('cURL 认证请求头提取', () => {
  it('兼容 Bash、CMD、PowerShell 的多行请求，保留大整数和令牌标点', () => {
    const headers = [`token: ${input.token}`, `user_id: ${input.userId}`, 'user_type: 100', 'platform: 7']
    const requests = [
      `curl 'https://example.test/?a=1&b=2' \\\n${headers.map(header => `  -H '${header}'`).join(' \\\n')}`,
      `curl ^"https://example.test/" ^\r\n${headers.map(header => `  -H ^"${header}^"`).join(' ^\r\n')}`,
      'curl.exe "https://example.test/" `\n' + headers.map(header => `  -H "${header}"`).join(' `\n'),
      String.raw`curl ^"https://example.test/^" -H ^"sec-ch-ua: ^\^"Chromium^\^";v=^\^"142^\^"^" ` + headers.map(header => `-H ^"${header}^"`).join(' '),
    ]
    for (const request of requests) expect(extractCurlCredentials(request)).toEqual({ ok: true, input })
  })
  it('识别大小写请求头、长选项、等号选项和紧邻 -H 的参数', () => {
    expect(extractCurlCredentials(`curl https://example.test --header='TOKEN: ${input.token}' --header "USER_ID: ${input.userId}" -H'user_type:100' -Hplatform:7 -H 'Accept: application/json'`)).toEqual({ ok: true, input })
  })
  it('处理 Bash 引号转义和 ANSI-C 引号', () => {
    const request = `curl https://example.test -H 'token: abc'\\''def' -H $'user_id: 123' -H 'user_type:100' -H 'platform:4'`
    expect(extractCurlCredentials(request)).toEqual({ ok: true, input: { token: "abc'def", userId: '123', userType: '100', platform: '4' } })
    expect(extractCurlCredentials(`curl https://example.test -H $'token: abc\\x3adef' -H 'user_id:123' -H 'user_type:100' -H 'platform:4'`)).toMatchObject({ ok: true, input: { token: 'abc:def' } })
  })
  it('仅读取请求头，不从 URL、数据正文或其他选项补齐缺失字段', () => {
    for (const request of [
      `curl 'https://example.test/?token=abc&user_id=123&user_type=100&platform=4'`,
      `curl https://example.test --data-raw '{"token":"abc","user_id":"123","user_type":"100","platform":"4"}'`,
      `curl https://example.test --data-raw '-H' 'token:abc' -H 'user_id:123' -H 'user_type:100' -H 'platform:4'`,
    ]) expect(extractCurlCredentials(request)).toMatchObject({ ok: false, error: expect.stringContaining('缺少请求头') })
  })
  it('重复相同值允许，冲突值不静默覆盖且不泄漏令牌', () => {
    expect(extractCurlCredentials(`curl https://example.test ${flags} -H 'platform: 7'`)).toEqual({ ok: true, input })
    const parsed = extractCurlCredentials(`curl https://example.test ${flags} -H 'token: another-secret'`)
    expect(parsed).toMatchObject({ ok: false, error: expect.stringContaining('多个不同值') })
    expect(JSON.stringify(parsed)).not.toContain('another-secret')
    expect(JSON.stringify(parsed)).not.toContain(input.token)
  })
  it('缺少任意请求头时提示具体名称，不使用默认平台补齐', () => {
    expect(extractCurlCredentials(`curl https://example.test -H 'token:abc' -H 'user_id:1' -H 'user_type:100'`)).toMatchObject({ ok: false, error: expect.stringContaining('platform') })
    expect(extractCurlCredentials('')).toMatchObject({ ok: false })
  })
  it('拒绝非法字段、未闭合引号、多个命令和控制字符', () => {
    for (const request of [
      `curl https://example.test ${flags.replace('platform: 7', 'platform: abc')}`,
      `curl https://example.test ${flags.replace('user_type: 100', 'user_type: -1')}`,
      `curl https://example.test ${flags} -H 'broken`,
      `curl https://example.test ${flags}; echo secret`,
      `curl https://example.test ${flags.replace(input.token, 'abc def')}`,
      `curl https://example.test ${flags.replace(input.token, 'abc\nInjected:bad')}`,
      `curl https://example.test ${flags.replace(`'token: ${input.token}'`, "$'token: abc\\nInjected:bad'")}`,
      `wget https://example.test ${flags}`,
      'curl https://example.test -H',
    ]) expect(extractCurlCredentials(request)).toMatchObject({ ok: false })
  })
})
