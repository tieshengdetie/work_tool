<script setup lang="ts">
import { submitInSandbox } from '../../sdk/submit'
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { ArrowLeft, Check, Copy, Download, ExternalLink, ImagePlus, KeyRound, LoaderCircle, Pencil, Pin, Plus, QrCode, RefreshCw, Search, ShieldCheck, Trash2, Upload, X } from '@lucide/vue'
import SearchBox from '../../sdk/components/SearchBox.vue'
import UiSwitch from '../../sdk/components/UiSwitch.vue'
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
    <div v-if="!detached" class="plugin-toolbar"><button class="text-button" @click="emit('back')"><ArrowLeft :size="15" />返回应用列表</button><button class="text-button" @click="detach"><ExternalLink :size="14" />独立窗口</button></div>
    <header class="auth-heading"><div class="auth-heading-icon"><ShieldCheck :size="28" /></div><div><h1>身份验证器</h1></div><span class="badge badge-emerald"><i class="status-dot" />离线可用</span></header>
    <div class="auth-actions"><SearchBox class="auth-search"><input v-model="query" aria-label="搜索认证账号" placeholder="搜索服务或账号" type="search" /></SearchBox><button class="button secondary" :disabled="busy" @click="open('restore')"><Upload :size="15" />恢复备份</button><button class="button secondary" :disabled="!accounts.length || busy || !ready" @click="open('backup')"><Download :size="15" />导出备份</button><button class="button primary" :disabled="busy || !ready" @click="open('add')"><Plus :size="17" />添加账号</button></div>
    <div v-if="error" class="inline-message error" role="alert"><span>{{ error }}</span><button :disabled="refreshing" @click="refresh"><RefreshCw :size="14" />重试</button></div>
    <div v-if="migration && !modal" class="callout warn migration-banner" role="status"><span>Google 迁移：已接收 {{ migration.received }}/{{ migration.total }} 张二维码，收齐后自动导入。</span><progress :value="migration.received" :max="migration.total" aria-label="已接收二维码" /><button class="text-button" :disabled="busy" @click="open('add')">继续导入</button></div>
    <div v-if="!ready && !error" class="auth-empty"><LoaderCircle :size="28" class="spin" /><h2>正在打开本机验证器…</h2></div>
    <template v-else-if="ready">
      <div class="account-section-label"><span>我的账号 <b>{{ accounts.length }}</b></span></div>
      <div v-if="filtered.length" class="auth-grid">
        <article v-for="a in filtered" :key="a.id" class="auth-account" :class="{ expiring: remaining(a) <= 5, pinned: a.pinned }">
          <div class="account-top"><span class="service-avatar">{{ (a.issuer || a.account).slice(0, 1).toLocaleUpperCase() }}</span><div class="account-label"><h2 :title="a.issuer || a.account">{{ a.issuer || a.account }}</h2><p :title="a.account">{{ a.account }}</p></div><button class="icon-button sm pin-button" :class="{ active: a.pinned }" :aria-label="`${a.pinned ? '取消置顶' : '置顶'} ${a.account}`" :title="a.pinned ? '取消置顶' : '置顶'" :disabled="busy" @click="pin(a)"><Pin :size="15" /></button></div>
          <div class="code-row"><button class="otp-code" :disabled="busy || !!error" :aria-label="`复制 ${a.issuer || a.account} 的验证码`" @click="copy(a)"><span>{{ code(a) }}</span><Check v-if="copied === a.id" :size="18" /><Copy v-else :size="17" /></button><div class="countdown" :title="`${remaining(a)} 秒后刷新`"><svg viewBox="0 0 40 40" aria-hidden="true"><circle class="ring-track" cx="20" cy="20" r="17" /><circle class="ring-progress" cx="20" cy="20" r="17" pathLength="100" :stroke-dasharray="`${ring(a)} 100`" /></svg><span>{{ remaining(a) }}</span></div></div>
          <footer><span>{{ a.algorithm }} · {{ a.digits }} 位 · {{ a.period }} 秒</span><div><button class="icon-button sm" :aria-label="`编辑 ${a.account}`" title="编辑账号" :disabled="busy" @click="open('edit', a)"><Pencil :size="14" /></button><button class="icon-button sm delete-button" :aria-label="`删除 ${a.account}`" title="删除账号" :disabled="busy" @click="open('delete', a)"><Trash2 :size="14" /></button></div></footer>
        </article>
      </div>
      <div v-else-if="query.trim()" class="auth-empty"><Search :size="30" /><h2>没有找到匹配的账号</h2><button class="button secondary" @click="query = ''">清空搜索</button></div>
      <div v-else class="auth-empty first-account"><div class="empty-key"><KeyRound :size="32" /></div><h2>添加你的第一个认证账号</h2><button class="button primary" @click="open('add')"><Plus :size="17" />添加账号</button></div>
    </template>
    <p v-if="message" class="toast-pill" role="status"><Check :size="16" />{{ message }}</p>

    <dialog ref="dialog" class="auth-dialog modal-box" aria-labelledby="auth-dialog-title" @cancel="onCancel">
      <form @submit.prevent="submit">
        <header class="modal-head"><h2 id="auth-dialog-title">{{ modalTitle }}</h2><button type="button" class="icon-button sm" aria-label="关闭对话框" :disabled="busy" @click="close"><X :size="20" /></button></header>
        <div class="modal-body">
          <template v-if="modal === 'add' || modal === 'edit'">
            <div v-if="modal === 'add'" class="segmented auth-tabs" role="group" aria-label="添加账号方式"><button type="button" :aria-pressed="addMode === 'manual'" :class="{ active: addMode === 'manual' }" :disabled="busy" @click="addMode = 'manual'; formError = ''"><KeyRound :size="15" />手动密钥</button><button type="button" :aria-pressed="addMode === 'uri'" :class="{ active: addMode === 'uri' }" :disabled="busy" @click="addMode = 'uri'; formError = ''">认证链接</button><button type="button" :aria-pressed="addMode === 'qr'" :class="{ active: addMode === 'qr' }" :disabled="busy" @click="addMode = 'qr'; formError = ''"><QrCode :size="15" />二维码</button></div>
            <div v-if="migration && modal === 'add'" class="migration-progress callout" role="status" aria-label="Google 迁移进度"><strong>Google 迁移 · 已接收 {{ migration.received }}/{{ migration.total }} 张二维码</strong><progress :value="migration.received" :max="migration.total" aria-label="已接收二维码" /><p>还需第 {{ migration.missing.join('、') }} 张，请继续导入同一次导出的二维码。收齐后一次性保存全部账号。</p><small>未完成的迁移最多保留 10 分钟，退出应用后需重新导入。</small><button type="button" class="text-button" :disabled="busy" @click="cancelMigration">清空迁移进度</button></div>
            <template v-if="modal === 'edit' || addMode === 'manual'">
              <div class="form-grid"><label class="field"><span>服务名称</span><input v-model="form.issuer" maxlength="100" placeholder="例如 GitHub" autocomplete="off" :disabled="busy" /></label><label class="field"><span>账号</span><input v-model="form.account" maxlength="200" placeholder="邮箱或用户名" required autocomplete="off" :disabled="busy" /></label></div>
              <label v-if="modal === 'add'" class="field"><span>Base32 密钥</span><input v-model="form.secret" aria-label="Base32 密钥" type="password" maxlength="512" placeholder="粘贴服务提供的密钥" required autocomplete="off" spellcheck="false" :disabled="busy" /></label>
              <details class="auth-advanced" :open="modal === 'edit'"><summary>验证码参数</summary><div class="auth-params"><label class="field"><span>算法</span><select v-model="form.algorithm" :disabled="busy"><option>SHA1</option><option>SHA256</option><option>SHA512</option></select></label><label class="field"><span>位数</span><select v-model.number="form.digits" :disabled="busy"><option :value="6">6 位</option><option :value="8">8 位</option></select></label><label class="field"><span>周期（秒）</span><input v-model.number="form.period" type="number" min="1" max="86400" step="1" required :disabled="busy" /></label></div></details>
              <p v-if="modal === 'edit'" class="auth-help">原密钥不回传到页面。需要更换密钥时，请重新添加账号。</p>
            </template>
            <label v-else-if="addMode === 'uri'" class="field"><span>认证链接或 Google 迁移链接</span><textarea v-model="uri" aria-label="认证链接或 Google 迁移链接" rows="5" placeholder="otpauth://totp/服务名称:账号?secret=…" spellcheck="false" autocomplete="off" required maxlength="65536" :disabled="busy" /><small>支持 otpauth://totp/ 与 otpauth-migration://offline?data=…，自动读取账号。</small></label>
            <div v-else class="qr-import"><QrCode :size="46" /><h3>导入认证二维码或 Google 迁移码</h3><p>Google 迁移码可逐张导入，收齐后自动保存并去重。</p><button type="button" class="button primary" :disabled="busy" @click="importQr('file')"><ImagePlus :size="17" />选择二维码图片</button><button type="button" class="button secondary" :disabled="busy" @click="importQr('clipboard')"><Copy :size="16" />读取剪贴板图片</button><small>支持 PNG / JPG / WebP / BMP / GIF<br />支持 Google 多账号迁移 · 暂不支持 HOTP 或摄像头扫描</small></div>
          </template>
          <template v-else-if="modal === 'delete'"><p class="delete-prompt">确定删除 <strong>{{ selected?.issuer || selected?.account }}</strong> 的认证账号？</p><p class="auth-help">{{ selected?.account }}</p><p class="callout warn">删除后将无法生成该账号的验证码。请先确认已有备份或其他登录方式。</p></template>
          <template v-else-if="modal === 'backup' || modal === 'restore'"><p class="auth-help">{{ modal === 'backup' ? '导出所有账号为密码加密的 .wtotp 文件，可在其他设备的 WorkTool 中恢复。' : '选择 WorkTool 导出的 .wtotp 加密备份，恢复时保留本机账号，并跳过重复账号。' }}</p><label class="field"><span>{{ modal === 'backup' ? '设置备份密码' : '备份密码' }}</span><input v-model="password" type="password" :autocomplete="modal === 'backup' ? 'new-password' : 'off'" maxlength="1024" required placeholder="至少 12 字节，建议较长的独立密码" :disabled="busy" /></label><label v-if="modal === 'backup'" class="field"><span>确认备份密码</span><input v-model="confirmation" type="password" autocomplete="new-password" maxlength="1024" required :disabled="busy" /></label><p class="callout warn">请妥善保管密码。密码丢失后无法解密备份，备份文件和密码请分开保存。</p></template>
          <template v-if="modal === 'restore'"><label class="recovery-option"><UiSwitch v-model="replaceExisting" :disabled="busy" />替换本机账号（用于文件损坏或系统密钥丢失）</label><template v-if="replaceExisting"><p class="callout warn">此操作会用备份替换全部本机账号，原加密文件将保留为恢复副本。请确认备份包含所需账号。</p><label class="field"><span>输入“替换”确认</span><input v-model="replaceConfirmation" required pattern="替换" :disabled="busy" autocomplete="off" /></label></template></template>
          <p v-if="formError" class="inline-message error" role="alert">{{ formError }}</p>
        </div>
        <footer class="modal-foot"><button type="button" class="button secondary" :disabled="busy" @click="close">{{ modal === 'add' && migration ? '稍后继续' : '取消' }}</button><button v-if="modal !== 'add' || addMode !== 'qr'" type="submit" @click="submitInSandbox" class="button" :class="modal === 'delete' ? 'danger-solid' : 'primary'" :disabled="busy"><LoaderCircle v-if="busy" :size="15" class="spin" />{{ busy ? '处理中…' : modal === 'backup' ? '选择位置并导出' : modal === 'restore' ? '选择备份并恢复' : modal === 'delete' ? '确认删除' : modal === 'edit' ? '保存修改' : '添加账号' }}</button><span v-else-if="busy" class="qr-busy"><LoaderCircle :size="15" class="spin" />正在识别…</span></footer>
      </form>
    </dialog>
  </section>
</template>

<style scoped>
.auth-heading { display: flex; align-items: center; gap: 14px; margin-bottom: 20px; }
.auth-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 18px; }
.auth-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(310px, 100%), 1fr)); gap: 14px; }
.auth-account {
  background: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: 14px;
  padding: 16px 18px 12px;
  box-shadow: var(--shadow-xs);
  transition: all 160ms var(--ease);
  position: relative;
  overflow: hidden;
}
.auth-account:hover { border-color: var(--accent-border); box-shadow: var(--shadow-sm); }
.auth-account.pinned::before {
  content: "";
  position: absolute;
  inset: 0 0 auto 0;
  height: 3px;
  background: linear-gradient(90deg, var(--accent), #2dd4bf);
}
.account-top { display: flex; align-items: center; gap: 11px; }
.service-avatar {
  width: 38px;
  height: 38px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  font-weight: 700;
  font-size: 15px;
  background: var(--accent-soft);
  color: var(--accent);
  flex-shrink: 0;
}
.account-label { flex: 1; min-width: 0; }
.account-label h2 { font-size: 14px; font-weight: 650; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.account-label p { font-size: 12px; color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.code-row { display: flex; align-items: center; justify-content: space-between; margin: 16px 0 14px; gap: 10px; }
.otp-code {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  padding: 5px 10px 5px 0;
  border-radius: 8px;
  color: var(--text-primary);
  transition: color 140ms;
}
.otp-code:hover { color: var(--accent); }
.otp-code span {
  font-family: var(--font-mono);
  font-size: 31px;
  font-weight: 700;
  letter-spacing: 0.06em;
  font-variant-numeric: tabular-nums;
  line-height: 1.1;
}
.auth-account.expiring .otp-code span, .auth-account.expiring .countdown { color: var(--amber); }
.countdown { position: relative; width: 40px; height: 40px; color: var(--accent); flex-shrink: 0; }
.countdown svg { width: 100%; height: 100%; transform: rotate(-90deg); fill: none; stroke-width: 3; }
.countdown .ring-track { stroke: var(--bg-muted); }
.countdown .ring-progress { stroke: currentColor; stroke-linecap: round; transition: stroke-dasharray 220ms linear; }
.countdown span { position: absolute; inset: 0; display: grid; place-items: center; font-family: var(--font-mono); font-size: 11px; font-weight: 650; }
.auth-account footer { display: flex; align-items: center; justify-content: space-between; padding-top: 9px; border-top: 1px solid var(--border-subtle); font-size: 11px; color: var(--text-muted); }

.auth-heading-icon, .empty-key { padding: 10px; background: var(--accent-soft); color: var(--accent); border-radius: 13px; }
.auth-search { flex: 1 1 210px; }
.account-section-label { font-size: 13px; font-weight: 600; margin: 16px 0 10px; }
.account-section-label b { color: var(--accent); font-variant-numeric: tabular-nums; }
.auth-account { container-type: inline-size; }
.otp-code span { white-space: nowrap; font-size: min(31px, 9.5cqw); }
.delete-button:hover:not(:disabled) { background: var(--rose-soft); color: var(--rose); }
.auth-empty, .qr-import { display: flex; flex-direction: column; align-items: center; gap: 12px; text-align: center; padding: 34px 12px; }
.auth-empty, .qr-import > svg, .auth-advanced summary, .inline-message button { color: var(--accent); }
.auth-empty h2 { color: var(--text-primary); }
.auth-help, .qr-import p, .qr-import small, .migration-progress small { font-size: 12px; color: var(--text-muted); }
.auth-dialog { overflow-wrap: anywhere; }
.auth-dialog form { display: flex; flex-direction: column; min-height: 0; }
.auth-params { display: grid; grid-template-columns: repeat(auto-fit, minmax(100px, 1fr)); gap: 8px; margin-top: 10px; }
.auth-tabs button { flex: auto; justify-content: center; }
.qr-import { padding-block: 16px; border: 1px dashed var(--border-strong); border-radius: 12px; }
.qr-import button { width: min(220px,100%); }
.recovery-option, .qr-busy, .inline-message button { display: flex; gap: 6px; align-items: center; }
.migration-banner { margin-bottom: 14px; flex-wrap: wrap; align-items: center; }
.migration-progress { flex-direction: column; }
.migration-progress progress { width: 100%; }
.toast-pill { position: fixed; bottom: 20px; left: 50%; translate: -50% 0; }
@media (max-width: 540px) { .auth-search { flex-basis: 100%; } .auth-actions .button { flex: auto; padding: 0 6px; font-size: 12px; } }
</style>
