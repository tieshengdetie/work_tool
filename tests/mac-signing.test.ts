import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  buildTauriEnv,
  DEFAULT_LOCAL_SIGNING_IDENTITY,
  parseCodesigningIdentities,
  resolveMacSigningIdentity,
} from '../scripts/dist-mac.mjs'

describe('macOS signing identity resolution', () => {
  it('parses valid codesigning identities from security find-identity output', () => {
    const output = [
      '  1) 0123456789ABCDEF0123456789ABCDEF01234567 "WorkTool Local Signing"',
      '  2) FEDCBA9876543210FEDCBA9876543210FEDCBA98 "Developer ID Application: Example Corp (TEAM123456)"',
      '  3) 0123456789ABCDEF0123456789ABCDEF01234567 "WorkTool Local Signing"',
      '     2 valid identities found',
    ].join('\n')
    expect(parseCodesigningIdentities(output)).toEqual([
      'WorkTool Local Signing',
      'Developer ID Application: Example Corp (TEAM123456)',
    ])
  })

  it('prefers explicit APPLE_SIGNING_IDENTITY over local certificates', () => {
    expect(
      resolveMacSigningIdentity(
        { APPLE_SIGNING_IDENTITY: 'Developer ID Application: Example (ABC1234567)' },
        [DEFAULT_LOCAL_SIGNING_IDENTITY],
      ),
    ).toEqual({
      identity: 'Developer ID Application: Example (ABC1234567)',
      source: 'env',
    })

    expect(
      resolveMacSigningIdentity(
        { APPLE_SIGNING_IDENTITY: '-' },
        [DEFAULT_LOCAL_SIGNING_IDENTITY],
      ),
    ).toEqual({
      identity: '-',
      source: 'env-adhoc',
    })
  })

  it('lets Tauri infer signing identity when APPLE_CERTIFICATE is set without APPLE_SIGNING_IDENTITY', () => {
    expect(
      resolveMacSigningIdentity(
        { APPLE_SIGNING_IDENTITY: '  ', APPLE_CERTIFICATE: 'base64-p12' },
        [DEFAULT_LOCAL_SIGNING_IDENTITY],
      ),
    ).toEqual({
      identity: null,
      source: 'apple-certificate',
    })
  })

  it('auto-selects the default local self-signed certificate when present in keychain', () => {
    expect(resolveMacSigningIdentity({}, [DEFAULT_LOCAL_SIGNING_IDENTITY])).toEqual({
      identity: DEFAULT_LOCAL_SIGNING_IDENTITY,
      source: 'local-cert',
    })
  })

  it('supports selecting a custom local certificate via WORKTOOL_MAC_SIGNING_IDENTITY and fails if missing', () => {
    expect(
      resolveMacSigningIdentity(
        { WORKTOOL_MAC_SIGNING_IDENTITY: 'Custom Local Cert' },
        ['Custom Local Cert'],
      ),
    ).toEqual({
      identity: 'Custom Local Cert',
      source: 'local-cert',
    })

    expect(() =>
      resolveMacSigningIdentity(
        { WORKTOOL_MAC_SIGNING_IDENTITY: 'Missing Cert' },
        [DEFAULT_LOCAL_SIGNING_IDENTITY],
      ),
    ).toThrow(/Missing Cert/)
  })

  it('blocks implicit ad-hoc signing when the local keychain is unavailable or lacks the expected identity', () => {
    expect(() => resolveMacSigningIdentity({}, [])).toThrow(/已停止本地打包/)
    expect(() => resolveMacSigningIdentity({ APPLE_SIGNING_IDENTITY: ' ', CI: 'false' }, ['Other Cert']))
      .toThrow(/WorkTool Local Signing/)
  })

  it.each(['true', '1'])('allows the existing CI fallback with CI=%s', (CI) => {
    expect(resolveMacSigningIdentity({ CI, APPLE_SIGNING_IDENTITY: '' }, [])).toEqual({
      identity: '-',
      source: 'adhoc',
    })
    expect(resolveMacSigningIdentity({ CI }, [DEFAULT_LOCAL_SIGNING_IDENTITY]).identity)
      .toBe(DEFAULT_LOCAL_SIGNING_IDENTITY)
  })

  it('strips empty optional Apple secrets from Tauri env and preserves non-empty values', () => {
    const env = buildTauriEnv(
      {
        PATH: '/usr/bin',
        APPLE_CERTIFICATE: '',
        APPLE_CERTIFICATE_PASSWORD: '   ',
        APPLE_ID: 'dev@example.com',
      },
      DEFAULT_LOCAL_SIGNING_IDENTITY,
    )
    expect(env.APPLE_SIGNING_IDENTITY).toBe(DEFAULT_LOCAL_SIGNING_IDENTITY)
    expect(env.APPLE_ID).toBe('dev@example.com')
    expect('APPLE_CERTIFICATE' in env).toBe(false)
    expect('APPLE_CERTIFICATE_PASSWORD' in env).toBe(false)

    const inferred = buildTauriEnv(
      { APPLE_SIGNING_IDENTITY: '', APPLE_CERTIFICATE: 'p12' },
      null,
    )
    expect('APPLE_SIGNING_IDENTITY' in inferred).toBe(false)
    expect(inferred.APPLE_CERTIFICATE).toBe('p12')
  })
})

describe('macOS Info.plist', () => {
  it('declares NSScreenCaptureUsageDescription for screenshot permission prompts', () => {
    const plist = readFileSync(resolve(process.cwd(), 'src-tauri/Info.plist'), 'utf8')
    expect(plist).toContain('<key>NSScreenCaptureUsageDescription</key>')
    expect(plist).toMatch(/<key>NSScreenCaptureUsageDescription<\/key>\s*<string>[^<]+<\/string>/)
  })
})
