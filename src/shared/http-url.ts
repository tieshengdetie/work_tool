export function parseHttpUrl(text: string): URL | undefined {
  const address = text.trim()
  // URL parsers repair missing slashes and strip some whitespace. Require a complete address.
  if (!/^https?:\/\/[^/?#]/i.test(address) || /[\s\u0000-\u001f\u007f-\u009f\\]/.test(address)) return
  try { return new URL(address) } catch { return undefined }
}
