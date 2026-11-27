<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { ArrowLeft, Check, Copy, Download, ExternalLink, ImagePlus, KeyRound, LoaderCircle, Pencil, Pin, Plus, QrCode, RefreshCw, Search, ShieldCheck, Trash2, Upload, X } from '@lucide/vue'
import { desktop, unwrap } from '../../sdk/desktop'
import { pageActive, useActiveInterval } from '../../sdk/page-activity'
import type { AuthenticatorAccount, AuthenticatorImportReport, AuthenticatorMigrationProgress } from '../../../src/shared/types'

defineProps<{ detached?: boolean }>()
const emit = defineEmits<{ back: [] }>()
const accounts = ref<AuthenticatorAccount[]>([]), query = ref(''), ready = ref(false), refreshing = ref(false)
const error = ref(''), message = ref(''), busy = ref(false), copied = ref(''), now = ref(Date.now())
const modal = ref<'' | 'add' | 'edit' | 'delete' | 'backup' | 'restore'>(''), addMode = ref<'manual' | 'uri' | 'qr'>('manual')
const dialog = ref<HTMLDialogElement>(), selected = ref<AuthenticatorAccount | null>(null)
const form = reactive({ issuer: '', account: '', secret: '', algorithm: 'SHA1', digits: 6, period: 30 })
const uri = ref(''), password = ref(''), confirmation = ref(''), formError = ref('')
const replaceExisting = ref(false), replaceConfirmation = ref('')
const migration = ref<AuthenticatorMigrationProgress | null>(null)
let toastTimer: ReturnType<typeof setTimeout>, copyTimer: ReturnType<typeof setTimeout>
let stopChanged: (() => void) | undefined, disposed = false, retryAfter = 0, refreshAgain = false
const filtered = computed(() => accounts.value.filter(a => `${a.issuer} ${a.account}`.toLocaleLowerCase().includes(query.value.trim().toLocaleLowerCase()))
  .sort((a,b) => Number(b.pinned) - Number(a.pinned) || (a.issuer || a.account).localeCompare(b.issuer || b.account)))
const titles = { add: '添加认证账号', edit: '编辑账号', delete: '删除认证账号', backup: '导出加密备份', restore: '从加密备份恢复' }
const modalTitle = computed(() => modal.value ? titles[modal.value] : '')
function remaining(a: AuthenticatorAccount): number { return Math.max(0, Math.ceil((a.validUntil - now.value) / 1000)) }
function ring(a: AuthenticatorAccount): number { return Math.max(0, Math.min(1, (a.validUntil - now.value) / (a.period * 1000))) * 100 }
function code(a: AuthenticatorAccount): string { const size = a.digits === 8 ? 4 : 3; return a.validUntil > now.value ? `${a.code.slice(0, size)} ${a.code.slice(size)}` : '··· ···' }
function notify(text: string): void { message.value = text; clearTimeout(toastTimer); toastTimer = setTimeout(() => { message.value = '' }, 4500) }
function report(result: AuthenticatorImportReport): boolean {
  migration.value = result.migration ?? null
  if (migration.value) return false
  notify(`已添加 ${result.added} 个账号${result.duplicates ? `，跳过 ${result.duplicates} 个重复账号` : ''}`)
  return true
}
async function refresh(): Promise<void> {
  if (disposed) return
  if (refreshing.value) { refreshAgain = true; return }
  refreshing.value = true
  try {
    const snapshot = unwrap(await desktop.authenticatorSnapshot())
    if (disposed) return
    accounts.value = snapshot.accounts
    migration.value = snapshot.migration ?? null
    now.value = Date.now()
    ready.value = true
    error.value = ''
    retryAfter = 0
  } catch (reason) {
    if (disposed) return
    error.value = (reason as Error).message
    retryAfter = Date.now() + 3000
  } finally {
    refreshing.value = false
    if (refreshAgain) {
      refreshAgain = false
      void refresh()
    }
  }
}
async function open(type: typeof modal.value, account: AuthenticatorAccount | null = null): Promise<void> {
  formError.value = ''; selected.value = account; uri.value = ''; password.value = ''; confirmation.value = ''
  replaceExisting.value = false; replaceConfirmation.value = ''
  Object.assign(form, { issuer: account?.issuer ?? '', account: account?.account ?? '', secret: '', algorithm: account?.algorithm ?? 'SHA1', digits: account?.digits ?? 6, period: account?.period ?? 30 })
  addMode.value = migration.value ? 'qr' : 'manual'; modal.value = type
  await nextTick(); dialog.value?.showModal()
}
function close(): void {
  if (busy.value) return
  dialog.value?.close(); modal.value = ''; form.secret = ''; uri.value = ''; password.value = ''; confirmation.value = ''; formError.value = ''
}
async function action(fn: () => Promise<void>): Promise<void> {
  if (busy.value) return
  busy.value = true; formError.value = ''
  try { await fn() } catch (reason) { if (modal.value) formError.value = (reason as Error).message; else error.value = (reason as Error).message }
  finally { busy.value = false }
}
async function submit(): Promise<void> {
  await action(async () => {
    if (modal.value === 'add') {
      if (addMode.value === 'qr') return
      const result = addMode.value === 'manual' ? unwrap(await desktop.authenticatorAdd({ ...form })) : unwrap(await desktop.authenticatorImportUri(uri.value))
      if (!report(result)) { uri.value = ''; await refresh(); return }
    } else if (modal.value === 'edit' && selected.value) {
      const { secret: _, ...settings } = form
      unwrap(await desktop.authenticatorUpdate({ ...settings, id: selected.value.id, pinned: selected.value.pinned })); notify('账号已更新')
    } else if (modal.value === 'delete' && selected.value) {
      unwrap(await desktop.authenticatorDelete(selected.value.id)); notify('账号已删除')
    } else if (modal.value === 'backup' || modal.value === 'restore') {
      if (new TextEncoder().encode(password.value).length < 12) throw new Error('备份密码至少需要 12 字节，建议使用较长的独立密码')
      if (modal.value === 'backup') {
        if (password.value !== confirmation.value) throw new Error('两次输入的密码不一致')
        if (!unwrap(await desktop.authenticatorBackup(password.value))) return
        notify('加密备份已保存，请妥善保管备份和密码')
      } else {
        if (replaceExisting.value && replaceConfirmation.value !== '替换') throw new Error('请输入“替换”确认覆盖本机账号')
        const result = unwrap(await desktop.authenticatorRestore(password.value, replaceExisting.value)); if (!result) return; report(result)
      }
    }
    busy.value = false; close(); await refresh()
  })
}
async function importQr(source: 'file' | 'clipboard'): Promise<void> {
  await action(async () => {
    const result = unwrap(await desktop.authenticatorImportQr(source)); if (!result) return
    if (!report(result)) { await refresh(); return }
    busy.value = false; close(); await refresh()
  })
}
async function cancelMigration(): Promise<void> {
  await action(async () => { unwrap(await desktop.authenticatorCancelMigration()); migration.value = null; notify('迁移进度已清空'); await refresh() })
}
async function pin(account: AuthenticatorAccount): Promise<void> {
  await action(async () => {
    const { code: _, validUntil: __, ...settings } = account
    unwrap(await desktop.authenticatorUpdate({ ...settings, pinned: !account.pinned })); await refresh()
  })
}
async function copy(account: AuthenticatorAccount): Promise<void> {
  await action(async () => {
    unwrap(await desktop.authenticatorCopy(account.id)); copied.value = account.id
    clearTimeout(copyTimer); copyTimer = setTimeout(() => { copied.value = '' }, 1800)
    notify('验证码已复制'); if (!remaining(account)) await refresh()
  })
}
async function detach(): Promise<void> { await action(async () => { unwrap(await desktop.openPlugin('authenticator')) }) }
function onCancel(event: Event): void { event.preventDefault(); close() }
watch(pageActive, active => {
  if (active && !refreshing.value) void refresh()
})
useActiveInterval(() => {
  const clockJump = Math.abs(Date.now() - now.value - 250) > 1500
  now.value = Date.now()
  if (refreshing.value || now.value < retryAfter) return
  const expired = accounts.value.some(account => account.validUntil <= now.value)
    || (migration.value && now.value >= migration.value.expiresAt)
  if (clockJump || !ready.value || expired) void refresh()
}, 250)
onMounted(() => {
  // The initial vault read can finish while the workspace is still gaining focus.
  if (!refreshing.value) void refresh()
  stopChanged = desktop.onAuthenticatorChanged(() => {
    if (pageActive.value) void refresh()
  })
})
onUnmounted(() => { disposed = true; clearTimeout(toastTimer); clearTimeout(copyTimer); stopChanged?.(); form.secret = ''; uri.value = ''; password.value = ''; confirmation.value = '' })
</script>

<template>
  <section class="plugin-page auth-page" aria-label="身份验证器">
    <div class="plugin-toolbar"><button v-if="!detached" class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><span v-else>独立应用窗口</span><button v-if="!detached" class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <header class="auth-heading"><div class="auth-heading-icon"><ShieldCheck :size="28" /></div><div><h1>身份验证器</h1><p>你的账号，一次一密。</p></div><span class="offline-badge"><i />离线可用</span></header>
    <div class="auth-actions"><label class="auth-search"><Search :size="17" /><input v-model="query" aria-label="搜索认证账号" placeholder="搜索服务或账号" type="search" /></label><button class="auth-button subtle" :disabled="busy" @click="open('restore')"><Upload :size="15" />恢复备份</button><button class="auth-button subtle" :disabled="!accounts.length || busy || !ready" @click="open('backup')"><Download :size="15" />导出备份</button><button class="auth-button main" :disabled="busy || !ready" @click="open('add')"><Plus :size="17" />添加账号</button></div>
    <div v-if="error" class="auth-error" role="alert"><span>{{ error }}</span><button :disabled="refreshing" @click="refresh"><RefreshCw :size="14" />重试</button></div>
    <div v-if="migration && !modal" class="auth-warning migration-banner" role="status"><span>Google 迁移：已接收 {{ migration.received }}/{{ migration.total }} 张二维码，收齐后自动导入。</span><button class="text-button" :disabled="busy" @click="open('add')">继续导入</button></div>
    <div v-if="!ready && !error" class="auth-empty"><LoaderCircle :size="28" class="spin" /><h2>正在打开本机验证器…</h2></div>
    <template v-else-if="ready">
      <div class="account-section-label"><span>我的账号 <b>{{ accounts.length }}</b></span><small>点击验证码即可复制</small></div>
      <div v-if="filtered.length" class="auth-grid">
        <article v-for="a in filtered" :key="a.id" class="auth-account" :class="{ expiring: remaining(a) <= 5, pinned: a.pinned }">
          <div class="account-top"><span class="service-avatar">{{ (a.issuer || a.account).slice(0, 1).toLocaleUpperCase() }}</span><div class="account-label"><h2 :title="a.issuer || a.account">{{ a.issuer || a.account }}</h2><p :title="a.account">{{ a.account }}</p></div><button class="auth-icon pin-button" :class="{ active: a.pinned }" :aria-label="`${a.pinned ? '取消置顶' : '置顶'} ${a.account}`" :title="a.pinned ? '取消置顶' : '置顶'" :disabled="busy" @click="pin(a)"><Pin :size="15" /></button></div>
          <div class="code-row"><button class="otp-code" :disabled="busy || !!error" :aria-label="`复制 ${a.issuer || a.account} 的验证码`" @click="copy(a)"><span>{{ code(a) }}</span><Check v-if="copied === a.id" :size="18" /><Copy v-else :size="17" /></button><div class="countdown" :title="`${remaining(a)} 秒后刷新`"><svg viewBox="0 0 40 40" aria-hidden="true"><circle class="ring-track" cx="20" cy="20" r="17" /><circle class="ring-progress" cx="20" cy="20" r="17" pathLength="100" :stroke-dasharray="`${ring(a)} 100`" /></svg><span>{{ remaining(a) }}</span></div></div>
          <footer><span>{{ a.algorithm }} · {{ a.digits }} 位 · {{ a.period }} 秒</span><div><button class="auth-icon" :aria-label="`编辑 ${a.account}`" title="编辑账号" :disabled="busy" @click="open('edit', a)"><Pencil :size="14" /></button><button class="auth-icon delete-button" :aria-label="`删除 ${a.account}`" title="删除账号" :disabled="busy" @click="open('delete', a)"><Trash2 :size="14" /></button></div></footer>
        </article>
      </div>
      <div v-else-if="query.trim()" class="auth-empty"><Search :size="30" /><h2>没有找到匹配的账号</h2><p>试试服务名称或账号中的其他关键词。</p><button class="auth-button subtle" @click="query = ''">清空搜索</button></div>
      <div v-else class="auth-empty first-account"><div class="empty-key"><KeyRound :size="32" /></div><h2>添加你的第一个认证账号</h2><p>在目标网站开启两步验证后，<br />导入网站提供的密钥、认证链接或二维码。</p><button class="auth-button main" @click="open('add')"><Plus :size="17" />添加账号</button><small>无需联网，每 30 秒生成一个新的验证码</small></div>
    </template>
    <div class="auth-storage-note"><ShieldCheck :size="15" /><span>密钥仅在本机加密保存，不同步到 MySQL。更换设备前请导出加密备份。</span></div>
    <p v-if="message" class="auth-toast" role="status"><Check :size="16" />{{ message }}</p>

    <dialog ref="dialog" class="auth-dialog" aria-labelledby="auth-dialog-title" @cancel="onCancel">
      <form @submit.prevent="submit">
        <header><h2 id="auth-dialog-title">{{ modalTitle }}</h2><button type="button" class="auth-icon" aria-label="关闭对话框" :disabled="busy" @click="close"><X :size="20" /></button></header>
        <div class="dialog-body">
          <template v-if="modal === 'add' || modal === 'edit'">
            <div v-if="modal === 'add'" class="auth-tabs" role="group" aria-label="添加账号方式"><button type="button" :aria-pressed="addMode === 'manual'" :class="{ active: addMode === 'manual' }" :disabled="busy" @click="addMode = 'manual'; formError = ''"><KeyRound :size="15" />手动密钥</button><button type="button" :aria-pressed="addMode === 'uri'" :class="{ active: addMode === 'uri' }" :disabled="busy" @click="addMode = 'uri'; formError = ''">认证链接</button><button type="button" :aria-pressed="addMode === 'qr'" :class="{ active: addMode === 'qr' }" :disabled="busy" @click="addMode = 'qr'; formError = ''"><QrCode :size="15" />二维码</button></div>
            <div v-if="migration && modal === 'add'" class="migration-progress" role="status" aria-label="Google 迁移进度"><strong>Google 迁移 · 已接收 {{ migration.received }}/{{ migration.total }} 张二维码</strong><p>还需第 {{ migration.missing.join('、') }} 张，请继续导入同一次导出的二维码。收齐后一次性保存全部账号。</p><small>未完成的迁移最多保留 10 分钟，退出应用后需重新导入。</small><button type="button" class="text-button" :disabled="busy" @click="cancelMigration">清空迁移进度</button></div>
            <template v-if="modal === 'edit' || addMode === 'manual'">
              <div class="auth-form-grid"><label class="field"><span>服务名称</span><input v-model="form.issuer" maxlength="100" placeholder="例如 GitHub" autocomplete="off" :disabled="busy" /></label><label class="field"><span>账号</span><input v-model="form.account" maxlength="200" placeholder="邮箱或用户名" required autocomplete="off" :disabled="busy" /></label></div>
              <label v-if="modal === 'add'" class="field"><span>Base32 密钥</span><input v-model="form.secret" aria-label="Base32 密钥" type="password" maxlength="512" placeholder="粘贴服务提供的密钥" required autocomplete="off" spellcheck="false" :disabled="busy" /><small>请使用网站提供的认证密钥，填写账号名称无法生成有效验证码。</small></label>
              <details class="auth-advanced" :open="modal === 'edit'"><summary>验证码参数</summary><p>参数须与目标服务一致；普通账号使用默认值即可。</p><div class="auth-params"><label class="field"><span>算法</span><select v-model="form.algorithm" :disabled="busy"><option>SHA1</option><option>SHA256</option><option>SHA512</option></select></label><label class="field"><span>位数</span><select v-model.number="form.digits" :disabled="busy"><option :value="6">6 位</option><option :value="8">8 位</option></select></label><label class="field"><span>周期（秒）</span><input v-model.number="form.period" type="number" min="1" max="86400" step="1" required :disabled="busy" /></label></div></details>
              <p v-if="modal === 'edit'" class="auth-help">原密钥不回传到页面。需要更换密钥时，请重新添加账号。</p>
            </template>
            <label v-else-if="addMode === 'uri'" class="field"><span>认证链接或 Google 迁移链接</span><textarea v-model="uri" aria-label="认证链接或 Google 迁移链接" rows="5" placeholder="otpauth://totp/服务名称:账号?secret=…" spellcheck="false" autocomplete="off" required maxlength="65536" :disabled="busy" /><small>支持 otpauth://totp/ 与 otpauth-migration://offline?data=…，自动读取账号。</small></label>
            <div v-else class="qr-import"><QrCode :size="46" /><h3>导入认证二维码或 Google 迁移码</h3><p>选择二维码图片，或先截图再从剪贴板导入。<br />支持 Google Authenticator「转移账号 → 导出账号」的二维码。<br />多张二维码可逐张导入，收齐后自动保存并去重。</p><button type="button" class="auth-button main" :disabled="busy" @click="importQr('file')"><ImagePlus :size="17" />选择二维码图片</button><button type="button" class="auth-button subtle" :disabled="busy" @click="importQr('clipboard')"><Copy :size="16" />读取剪贴板图片</button><small>支持 PNG / JPG / WebP / BMP / GIF<br />支持 Google 多账号迁移 · 暂不支持 HOTP 或摄像头扫描</small></div>
          </template>
          <template v-else-if="modal === 'delete'"><p class="delete-prompt">确定删除 <strong>{{ selected?.issuer || selected?.account }}</strong> 的认证账号？</p><p class="auth-help">{{ selected?.account }}</p><p class="auth-warning">删除后将无法生成该账号的验证码。请先确认已有备份或其他登录方式。</p></template>
          <template v-else-if="modal === 'backup' || modal === 'restore'"><p class="auth-help">{{ modal === 'backup' ? '导出所有账号为密码加密的 .wtotp 文件，可在其他设备的 WorkTool 中恢复。' : '选择 WorkTool 导出的 .wtotp 加密备份，恢复时保留本机账号，并跳过重复账号。' }}</p><label class="field"><span>{{ modal === 'backup' ? '设置备份密码' : '备份密码' }}</span><input v-model="password" type="password" :autocomplete="modal === 'backup' ? 'new-password' : 'off'" maxlength="1024" required placeholder="至少 12 字节，建议较长的独立密码" :disabled="busy" /></label><label v-if="modal === 'backup'" class="field"><span>确认备份密码</span><input v-model="confirmation" type="password" autocomplete="new-password" maxlength="1024" required :disabled="busy" /></label><p class="auth-warning">请妥善保管密码。密码丢失后无法解密备份，备份文件和密码请分开保存。</p></template>
          <template v-if="modal === 'restore'"><label class="recovery-option"><input v-model="replaceExisting" type="checkbox" :disabled="busy" />替换本机账号（用于文件损坏或系统密钥丢失）</label><template v-if="replaceExisting"><p class="auth-warning">此操作会用备份替换全部本机账号，原加密文件将保留为恢复副本。请确认备份包含所需账号。</p><label class="field"><span>输入“替换”确认</span><input v-model="replaceConfirmation" required pattern="替换" :disabled="busy" autocomplete="off" /></label></template></template>
          <p v-if="formError" class="auth-error" role="alert">{{ formError }}</p>
        </div>
        <footer><button type="button" class="auth-button subtle" :disabled="busy" @click="close">{{ modal === 'add' && migration ? '稍后继续' : '取消' }}</button><button v-if="modal !== 'add' || addMode !== 'qr'" type="submit" class="auth-button" :class="modal === 'delete' ? 'danger' : 'main'" :disabled="busy"><LoaderCircle v-if="busy" :size="15" class="spin" />{{ busy ? '处理中…' : modal === 'backup' ? '选择位置并导出' : modal === 'restore' ? '选择备份并恢复' : modal === 'delete' ? '确认删除' : modal === 'edit' ? '保存修改' : '添加账号' }}</button><span v-else-if="busy" class="qr-busy"><LoaderCircle :size="15" class="spin" />正在识别…</span></footer>
      </form>
    </dialog>
  </section>
</template>

<style scoped>
.auth-page { --auth-ink: #192e39; --auth-green: #187c67; --auth-line: #dce5e4; max-width: 1080px; margin: 0 auto; color: var(--auth-ink); }
.auth-heading { display: flex; align-items: center; gap: 15px; padding: 18px 0 30px; }.auth-heading-icon { display: grid; place-items: center; width: 56px; height: 56px; border-radius: 17px; color: #bdecd8; background: #203c43; box-shadow: 0 4px 12px #203c4314; }.auth-heading h1 { font-size: 26px; letter-spacing: 1px; font-weight: 600; }.auth-heading p { margin-top: 6px; color: #7c8b8e; font-size: 12px; letter-spacing: .5px; }.offline-badge { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; background: #e8f3ec; border: 1px solid #d8e8df; padding: 6px 10px; border-radius: 20px; font-size: 11px; color: #42785e; white-space: nowrap; }.offline-badge i { height: 5px; width: 5px; border-radius: 50%; background: #4a9977; }
.auth-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 27px; }.auth-search { min-width: 190px; flex: 1; display: flex; gap: 8px; align-items: center; background: #fff; border: 1px solid var(--auth-line); border-radius: 8px; padding: 0 12px; color: #819091; }.auth-search input { height: 39px; min-width: 0; width: 100%; border: 0; background: transparent; font-size: 13px; box-shadow: none; }.auth-search:focus-within { border-color: var(--auth-green); }
.auth-button { display: inline-flex; justify-content: center; align-items: center; gap: 7px; padding: 10px 13px; min-height: 39px; border: 1px solid transparent; border-radius: 8px; font-size: 12px; font-weight: 500; white-space: nowrap; transition: background .15s, border-color .15s; }.auth-button.main { color: #fff; background: #203c43; border-color: #203c43; }.auth-button.main:hover:not(:disabled) { background: #31565d; }.auth-button.subtle { color: #576b70; background: #fff; border-color: var(--auth-line); }.auth-button.subtle:hover:not(:disabled) { background: #eff5f2; border-color: #abc2bb; }.auth-button.danger { background: #ba4949; color: #fff; }.auth-button:disabled { opacity: .45; }.account-section-label { display: flex; justify-content: space-between; align-items: center; margin-bottom: 12px; font-size: 12px; color: #62787e; }.account-section-label b { font: 11px 'Cascadia Code', Consolas, monospace; color: #7e9195; background: #e5ebea; padding: 2px 6px; border-radius: 4px; margin-left: 5px; }.account-section-label small { font-size: 11px; color: #8a9899; }
.auth-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 15px; }.auth-account { min-width: 0; border: 1px solid var(--auth-line); border-radius: 12px; background: linear-gradient(135deg, #fff 55%, #f5f9f6); padding: 20px 22px 0; box-shadow: 0 2px 5px #253d3903; }.auth-account.pinned { border-top-color: #89b4a2; }.account-top { display: flex; gap: 11px; align-items: center; }.service-avatar { display: grid; place-items: center; flex-shrink: 0; width: 37px; height: 37px; border-radius: 10px; color: #55746e; background: #eaf0ec; font: 18px Georgia, 'Songti SC', serif; }.account-label { min-width: 0; }.account-label h2 { font-size: 14px; font-weight: 600; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }.account-label p { font-size: 11px; margin-top: 5px; color: #839195; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }.auth-icon { display: grid; flex-shrink: 0; place-items: center; width: 29px; height: 29px; border-radius: 6px; color: #8c9a9c; }.auth-icon:hover:not(:disabled) { background: #eaf1ed; color: #355d54; }.pin-button { margin-left: auto; }.pin-button.active { color: #22765d; background: #edf5ee; }.delete-button:hover:not(:disabled) { background: #fff0ee; color: #b94848; }.code-row { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin: 22px 0 19px; }.otp-code { display: flex; align-items: center; gap: 12px; padding: 5px 0; min-width: 0; color: #214b43; }.otp-code span { font: 34px/1.15 'Cascadia Code', 'SFMono-Regular', Consolas, monospace; font-variant-numeric: tabular-nums; letter-spacing: 1px; white-space: nowrap; }.otp-code svg { color: #86a79c; opacity: 0; transition: opacity .15s; }.otp-code:hover svg, .otp-code:focus-visible svg { opacity: 1; }.countdown { position: relative; flex-shrink: 0; width: 38px; height: 38px; color: #3e8874; }.countdown svg { position: absolute; inset: 0; width: 100%; height: 100%; fill: none; stroke-width: 2.5; transform: rotate(-90deg); }.ring-track { stroke: #e3eeea; }.ring-progress { stroke: currentColor; stroke-linecap: round; }.countdown span { position: absolute; inset: 0; display: grid; place-items: center; font: 11px 'Cascadia Code', Consolas, monospace; }.auth-account.expiring .countdown, .auth-account.expiring .otp-code { color: #b77a38; }.auth-account footer { display: flex; align-items: center; justify-content: space-between; padding: 8px 0; border-top: 1px solid #edf0ed; color: #90a09f; font-size: 10px; }.auth-account footer > div { display: flex; gap: 2px; }
.auth-empty { display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 15px; padding: 75px 20px; color: #819793; }.auth-empty h2 { color: #3a555b; font-size: 17px; font-weight: 500; }.auth-empty p { color: #7f9295; font-size: 13px; line-height: 1.85; }.auth-empty small { color: #a0aeae; font-size: 11px; }.first-account { border: 1px dashed #cddbd5; border-radius: 12px; background: radial-gradient(ellipse at 50% 10%, #eaf1eb, #ffffff70 60%); }.empty-key { width: 75px; height: 75px; display: grid; place-items: center; background: #e1ebe3; color: #507b65; border-radius: 22px; margin-bottom: 8px; transform: rotate(-6deg); }.empty-key svg { transform: rotate(6deg); }.auth-storage-note { display: flex; gap: 7px; margin-top: 22px; align-items: flex-start; font-size: 11px; color: #8c9b9c; line-height: 1.7; }.auth-storage-note svg { margin-top: 2px; }.auth-error { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; border: 1px solid #f0c8be; background: #fff3ef; color: #9f4c38; padding: 12px 14px; border-radius: 8px; font-size: 12px; line-height: 1.7; margin: 10px 0 16px; overflow-wrap: anywhere; }.auth-error button { display: inline-flex; align-items: center; gap: 5px; margin-left: auto; white-space: nowrap; }.auth-toast { position: fixed; bottom: 25px; left: 50%; transform: translateX(-50%); z-index: 50; display: flex; align-items: center; gap: 8px; max-width: 90vw; background: #203c43; color: #e8f6ef; box-shadow: 0 5px 20px #152f3930; padding: 13px 20px; border-radius: 10px; font-size: 13px; }
.migration-banner { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 18px; }.migration-progress { padding: 14px; background: #edf5f0; border: 1px solid #d5e5d9; border-radius: 9px; color: #416b57; font-size: 12px; line-height: 1.8; }.migration-progress strong { font-weight: 600; }.migration-progress p { margin-top: 7px; }.migration-progress small { display: block; margin: 7px 0; color: #83998b; font-size: 11px; }.migration-progress .text-button { color: #517b62; }
.recovery-option { display: flex; align-items: flex-start; gap: 8px; font-size: 12px; color: #768b84; line-height: 1.7; }.recovery-option input { accent-color: var(--auth-green); margin-top: 3px; }
.auth-dialog { width: min(530px, calc(100vw - 36px)); max-height: calc(100vh - 50px); padding: 0; border: 1px solid var(--auth-line); border-radius: 15px; background: #fff; color: var(--auth-ink); box-shadow: 0 25px 90px #1e3f4d35; overflow: auto; }.auth-dialog::backdrop { background: #152f3c70; }.auth-dialog header { display: flex; align-items: center; justify-content: space-between; gap: 15px; padding: 21px 24px 16px; border-bottom: 1px solid #edf0ed; }.auth-dialog header h2 { font-size: 18px; font-weight: 600; }.dialog-body { padding: 22px 24px; display: flex; flex-direction: column; gap: 20px; }.auth-dialog footer { display: flex; justify-content: flex-end; gap: 10px; padding: 15px 24px; border-top: 1px solid #edf0ed; background: #f7f9f7; }.auth-tabs { display: flex; border-radius: 8px; background: #eff3f1; padding: 4px; gap: 3px; }.auth-tabs button { flex: 1; display: flex; align-items: center; justify-content: center; gap: 6px; padding: 9px 5px; font-size: 12px; color: #7d8e8c; border-radius: 5px; }.auth-tabs button.active { background: #fff; box-shadow: 0 1px 4px #31493612; color: #2e6454; }.auth-form-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 13px; }.auth-dialog .field > span { font-size: 12px; color: #4c686b; }.auth-dialog .field small { font-size: 11px; color: #91a09e; line-height: 1.6; }.auth-dialog .field input, .auth-dialog .field textarea, .auth-dialog .field select { font-size: 13px; border-radius: 7px; border-color: #d8e1dc; }.auth-dialog select { height: 40px; border: 1px solid #d8e1dc; background: #fff; color: var(--auth-ink); padding: 0 8px; }.auth-dialog input:focus, .auth-dialog textarea:focus { border-color: #5a9c83; box-shadow: 0 0 0 2px #5a9c8315; }.auth-dialog textarea { font-family: 'Cascadia Code', Consolas, monospace; resize: vertical; }.auth-advanced { font-size: 12px; color: #6c8381; }.auth-advanced summary { cursor: pointer; padding: 4px 0; }.auth-advanced p { margin: 9px 0 14px; font-size: 11px; color: #97a3a1; }.auth-params { display: grid; grid-template-columns: 1fr 1fr 1.2fr; gap: 12px; }.auth-help { font-size: 12px; color: #839592; line-height: 1.9; overflow-wrap: anywhere; }.auth-warning { font-size: 12px; color: #9d7743; background: #fbf7ec; padding: 12px 14px; line-height: 1.8; border-radius: 7px; }.delete-prompt { font-size: 14px; line-height: 1.8; overflow-wrap: anywhere; }.qr-import { display: flex; flex-direction: column; align-items: center; gap: 16px; text-align: center; color: #799388; padding: 10px 0; }.qr-import h3 { color: #3a5e57; font-size: 14px; font-weight: 500; }.qr-import p { font-size: 12px; line-height: 1.9; color: #8c9b97; }.qr-import small { font-size: 11px; color: #a3afaa; line-height: 1.9; }.qr-import .auth-button { width: 230px; }.qr-busy { display: inline-flex; align-items: center; gap: 5px; color: #6f8d83; font-size: 12px; }
@media (min-width: 1300px) { .auth-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); } }
@media (max-width: 720px) { .auth-grid { grid-template-columns: 1fr; }.auth-search { flex-basis: 100%; }.auth-heading { padding-bottom: 22px; }.auth-actions { margin-bottom: 20px; }.auth-actions > button { flex: 1; }.otp-code span { font-size: 32px; } }
@media (prefers-reduced-motion: reduce) { * { transition: none !important; } }
</style>
