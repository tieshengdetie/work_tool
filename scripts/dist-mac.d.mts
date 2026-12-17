export const DEFAULT_LOCAL_SIGNING_IDENTITY: string

export type SigningIdentitySource = 'env' | 'env-adhoc' | 'apple-certificate' | 'local-cert' | 'adhoc'

export interface ResolvedSigningIdentity {
  identity: string | null
  source: SigningIdentitySource
}

export function parseCodesigningIdentities(output: string): string[]

export function resolveMacSigningIdentity(
  env?: NodeJS.ProcessEnv,
  availableIdentities?: string[],
): ResolvedSigningIdentity

export function buildTauriEnv(
  baseEnv?: NodeJS.ProcessEnv,
  identity?: string | null,
): NodeJS.ProcessEnv
