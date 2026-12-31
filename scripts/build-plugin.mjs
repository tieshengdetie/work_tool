import { createHash, sign } from 'node:crypto'
import { zstdCompressSync, constants as zlibConstants } from 'node:zlib'
import { mkdir, readFile, writeFile, readdir, rm } from 'node:fs/promises'
import { resolve, dirname, basename } from 'node:path'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { build } from 'vite'
import vue from '@vitejs/plugin-vue'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const [selection, output] = process.argv.slice(2)
const official = selection === '--official'
if (!selection) throw new Error('npm run plugin:build -- <plugin directory> [output directory]')
const sources = official
  ? (await readdir(resolve(root, 'plugins'), { withFileTypes: true })).filter(entry => entry.isDirectory()).map(entry => resolve(root, 'plugins', entry.name))
  : [resolve(selection)]

const officialFiles = []
const catalogPlugins = []
const baseUrl = (process.env.WORKTOOL_PLUGIN_BASE_URL || 'https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest').replace(/\/+$/, '')
for (const source of sources) {
  const manifest = await readFile(resolve(source, 'manifest.json'), 'utf8').then(JSON.parse).catch(error => {
    if (official && error.code === 'ENOENT') return null
    throw error
  })
  if (!manifest || (official && !manifest.official)) continue
  delete manifest.official
  const destination = resolve(output || (official ? '.worktool-packages/official' : '.worktool-packages'), `${manifest.id}-${manifest.version}.wtplugin`)
  const built = await build({
    configFile: false, root: source, plugins: [vue()], publicDir: false, logLevel: 'warn',
    define: { 'process.env.NODE_ENV': '"production"', __VUE_OPTIONS_API__: true, __VUE_PROD_DEVTOOLS__: false, __VUE_PROD_HYDRATION_MISMATCH_DETAILS__: false },
    build: { write: false, target: ['es2021', 'chrome100', 'safari14'], assetsInlineLimit: Infinity,
      lib: { entry: resolve(source, 'main.ts'), name: 'WorkToolPlugin', formats: ['iife'], fileName: 'app', cssFileName: 'app' },
      rollupOptions: { output: { inlineDynamicImports: true } } }
  })
  const result = Array.isArray(built) ? built[0] : built
  const script = result.output.find(item => item.type === 'chunk' && item.isEntry)
  const style = result.output.find(item => item.fileName === 'app.css')
  let worker
  if (manifest.worker) {
    const target = process.env.TAURI_ENV_TARGET_TRIPLE || execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)?.[1]
    if (!target) throw new Error('Cannot determine Rust target')
    const targetDirectory = resolve(root, '.worktool-packages', 'workers-target')
    const args = ['build', '--release', '--locked', '--target', target, '--target-dir', targetDirectory, '--manifest-path', resolve(source, 'native', 'Cargo.toml')]
    execFileSync('cargo', args, { stdio: 'inherit' })
    if (manifest.worker.signing === 'required' && !process.env.WORKTOOL_PLUGIN_SIGNING_KEY) throw new Error('Official worker package requires a signing key')
    const binaryName = `${manifest.worker.binary}${target.includes('-windows-') ? '.exe' : ''}`
    worker = await readFile(resolve(targetDirectory, target, 'release', binaryName))
    manifest.worker = { protocol: 1, target, entry: binaryName }
  }
  const assets = {
    'manifest.json': Buffer.from(JSON.stringify(manifest)),
    [manifest.entry]: Buffer.from(script.code),
    [manifest.style]: Buffer.from(style?.source ?? ''),
    [manifest.icon]: await readFile(resolve(source, manifest.icon)),
  }
  if (worker) assets[manifest.worker.entry] = worker
  const files = Object.fromEntries(Object.entries(assets).map(([name, bytes]) => [name, {
    sha256: createHash('sha256').update(bytes).digest('hex'), data: bytes.toString('base64')
  }]))
  await mkdir(dirname(destination), { recursive: true })
  const envelope = { format: 1, files }
  if (process.env.WORKTOOL_PLUGIN_SIGNING_KEY) {
    const key = await readFile(process.env.WORKTOOL_PLUGIN_SIGNING_KEY)
    const signed = 'worktool-plugin-v1\n' + Object.keys(files).sort().map(name => `${name} ${files[name].sha256}\n`).join('')
    envelope.signature = sign(null, Buffer.from(signed), key).toString('base64')
  }
  await writeFile(destination, JSON.stringify(envelope))
  if (official) {
    officialFiles.push(basename(destination))
    const rawPkg = Buffer.from(JSON.stringify(envelope))
    const sha256 = createHash('sha256').update(rawPkg).digest('hex')
    const sha8 = sha256.slice(0, 8)
    const target = manifest.worker?.target || 'any'
    const baseStem = target === 'any'
      ? `${manifest.id}-${manifest.version}`
      : `${manifest.id}-${manifest.version}-${target}`
    const assetName = `${baseStem}-${sha8}.wtplugin.zst`
    const compressedPkg = zstdCompressSync(rawPkg, {
      params: { [zlibConstants.ZSTD_c_compressionLevel]: 19 },
    })
    const compressedDest = resolve(dirname(destination), assetName)
    await writeFile(compressedDest, compressedPkg)
    officialFiles.push(assetName)
    catalogPlugins.push({
      id: manifest.id,
      manifest,
      icon: `data:image/png;base64,${assets[manifest.icon].toString('base64')}`,
      fileName: basename(destination),
      assetName,
      url: `${baseUrl}/${assetName}`,
      sha256,
      size: rawPkg.length,
      compressedSize: compressedPkg.length,
      target,
      signed: Boolean(envelope.signature),
    })
  }
  console.log(destination)
}

if (official) {
  const directory = resolve(output || '.worktool-packages/official')
  const index = resolve(directory, 'index.txt')
  const previous = await readFile(index, 'utf8').catch(error => {
    if (error.code === 'ENOENT') return ''
    throw error
  })
  const rawOnlyFiles = officialFiles.filter(name => name.endsWith('.wtplugin')).sort()
  await writeFile(index, rawOnlyFiles.join('\n') + '\n')
  const catalog = {
    schema: 1,
    updatedAt: new Date().toISOString(),
    plugins: catalogPlugins.sort((a, b) => a.id.localeCompare(b.id) || a.target.localeCompare(b.target)),
  }
  await writeFile(resolve(directory, 'catalog.json'), JSON.stringify(catalog, null, 2) + '\n')
  for (const name of previous.split(/\r?\n/)) {
    if (/^[a-zA-Z0-9][\w.+-]*\.wtplugin(?:\.zst)?$/.test(name) && !officialFiles.includes(name)) {
      await rm(resolve(directory, name), { force: true })
    }
  }
  // 清理旧的 .wtplugin.zst 残留文件
  for (const entry of await readdir(directory)) {
    if (entry.endsWith('.wtplugin.zst') && !officialFiles.includes(entry)) {
      await rm(resolve(directory, entry), { force: true })
    }
  }
}
