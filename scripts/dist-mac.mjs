import { execFileSync, spawnSync } from 'node:child_process'
import { dirname, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

export const DEFAULT_LOCAL_SIGNING_IDENTITY = 'WorkTool Local Signing'

const OPTIONAL_APPLE_ENV_KEYS = [
  'APPLE_CERTIFICATE',
  'APPLE_CERTIFICATE_PASSWORD',
  'APPLE_ID',
  'APPLE_PASSWORD',
  'APPLE_TEAM_ID',
  'APPLE_API_ISSUER',
  'APPLE_API_KEY',
  'APPLE_API_KEY_PATH',
  'APPLE_PROVIDER_SHORT_NAME',
]

export function parseCodesigningIdentities(output) {
  const identities = []
  const seen = new Set()
  for (const line of String(output ?? '').split(/\r?\n/)) {
    const match = line.match(/^\s*\d+\)\s+[0-9A-Fa-f]{40}\s+"([^"]+)"/)
    if (!match) continue
    const name = match[1].trim()
    if (!name || seen.has(name)) continue
    seen.add(name)
    identities.push(name)
  }
  return identities
}

export function resolveMacSigningIdentity(env = process.env, availableIdentities = []) {
  const explicit = env.APPLE_SIGNING_IDENTITY?.trim()
  if (explicit) {
    return {
      identity: explicit,
      source: explicit === '-' ? 'env-adhoc' : 'env',
    }
  }

  if (env.APPLE_CERTIFICATE?.trim()) {
    return {
      identity: null,
      source: 'apple-certificate',
    }
  }

  const requestedLocal = env.WORKTOOL_MAC_SIGNING_IDENTITY?.trim()
  if (requestedLocal) {
    if (availableIdentities.includes(requestedLocal)) {
      return { identity: requestedLocal, source: 'local-cert' }
    }
    const found = availableIdentities.length > 0 ? availableIdentities.join(', ') : '（未找到可用的代码签名证书）'
    throw new Error(
      `未在 macOS 钥匙串中找到指定的签名证书 "${requestedLocal}"。当前可用代码签名证书：${found}。` +
      '可先运行 npm run mac:cert 创建本地自签名证书，或通过 APPLE_SIGNING_IDENTITY="-" 显式使用 ad-hoc 签名。',
    )
  }

  if (availableIdentities.includes(DEFAULT_LOCAL_SIGNING_IDENTITY)) {
    return { identity: DEFAULT_LOCAL_SIGNING_IDENTITY, source: 'local-cert' }
  }

  if (env.CI === 'true' || env.CI === '1') {
    return { identity: '-', source: 'adhoc' }
  }

  throw new Error(
    `未找到 "${DEFAULT_LOCAL_SIGNING_IDENTITY}"，已停止本地打包，避免覆盖安装后录屏权限失效。` +
    '请先检查当前终端能否访问登录钥匙串，首次配置可运行 npm run mac:cert。' +
    '仅在需要临时签名包时显式设置 APPLE_SIGNING_IDENTITY="-"。',
  )
}

export function buildTauriEnv(baseEnv, identity) {
  const nextEnv = { ...baseEnv }
  for (const key of OPTIONAL_APPLE_ENV_KEYS) {
    if (typeof nextEnv[key] === 'string' && nextEnv[key].trim() === '') {
      delete nextEnv[key]
    }
  }
  if (identity) {
    nextEnv.APPLE_SIGNING_IDENTITY = identity
  } else {
    delete nextEnv.APPLE_SIGNING_IDENTITY
  }
  return nextEnv
}

function listKeychainIdentities() {
  if (process.platform !== 'darwin') return []
  try {
    const output = execFileSync('security', ['find-identity', '-v', '-p', 'codesigning'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    })
    return parseCodesigningIdentities(output)
  } catch {
    return []
  }
}

function main() {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
  const needsKeychainLookup = !process.env.APPLE_SIGNING_IDENTITY?.trim() && !process.env.APPLE_CERTIFICATE?.trim()
  const availableIdentities = needsKeychainLookup ? listKeychainIdentities() : []
  const resolved = resolveMacSigningIdentity(process.env, availableIdentities)

  if (resolved.identity === '-') {
    console.warn(
      `[worktool] 使用 ad-hoc 签名 ("-")。重新构建覆盖安装后 macOS 屏幕录制/辅助功能/输入监控权限会失效；` +
      `建议运行 "npm run mac:cert" 创建本地自签名证书 "${DEFAULT_LOCAL_SIGNING_IDENTITY}"，或设置 APPLE_SIGNING_IDENTITY 环境变量。`,
    )
  } else if (resolved.source === 'apple-certificate') {
    console.log('[worktool] 使用环境变量 APPLE_CERTIFICATE 提供的证书进行 macOS 代码签名')
  } else {
    console.log(`[worktool] 使用 macOS 代码签名身份 (${resolved.source}): ${resolved.identity}`)
  }

  const tauriBin = resolve(root, 'node_modules', '.bin', process.platform === 'win32' ? 'tauri.cmd' : 'tauri')
  const extraArgs = process.argv.slice(2)
  const result = spawnSync(tauriBin, ['build', '--bundles', 'dmg', ...extraArgs], {
    cwd: root,
    env: buildTauriEnv(process.env, resolved.identity),
    stdio: 'inherit',
  })

  if (result.error) {
    throw result.error
  }
  process.exit(result.status ?? 1)
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main()
}
