<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { Check, CircleHelp, Eye, EyeOff, KeyRound, LoaderCircle, PlugZap, ShieldCheck, Trash2 } from '@lucide/vue'
import type { DatabaseInput, DatabaseProfile } from '../../../src/shared/types'
import { desktop, unwrap } from '../desktop'

const props = defineProps<{ scope: string; profile: DatabaseProfile | null; configured?: boolean }>()
const emit = defineEmits<{ saved: []; busy: [value: boolean] }>()
const form = reactive<DatabaseInput>({ host: '', port: 3306, user: '', password: '', database: '', tls: false })
const keepPassword = ref(false)
const visible = ref(false)
const busy = ref('')
const message = ref('')
const error = ref(false)
const removing = ref(false)
const isApp = computed(() => props.scope === 'app')
watch(() => `${props.scope}:${JSON.stringify(props.profile)}`, () => {
  const profile = props.profile
  Object.assign(form, { host: profile?.host ?? '', port: profile?.port ?? 3306, user: profile?.user ?? '', password: '', database: profile?.database ?? '', tls: profile?.tls ?? false })
  keepPassword.value = Boolean(profile?.hasPassword)
  message.value = ''; removing.value = false
}, { immediate: true })
function input(): DatabaseInput {
  return { ...form, port: Number(form.port), password: keepPassword.value ? undefined : form.password }
}
async function perform(action: 'test' | 'save' | 'remove'): Promise<void> {
  emit('busy', true)
  busy.value = action; message.value = ''; error.value = false
  try {
    if (action === 'remove') { unwrap(await desktop.removeDatabase(props.scope)); message.value = '已移除本机连接配置，数据库中的数据未删除'; emit('saved') }
    else { message.value = unwrap(await (action === 'test' ? desktop.testDatabase(props.scope, input()) : desktop.saveDatabase(props.scope, input()))); if (action === 'save') { keepPassword.value = keepPassword.value || Boolean(form.password); form.password = ''; emit('saved') } }
  } catch (err) { error.value = true; message.value = (err as Error).message }
  finally { busy.value = ''; removing.value = false; emit('busy', false) }
}
</script>

<template>
  <form class="database-form" @submit.prevent="perform('save')">
    <div class="section-title"><div><h2>{{ isApp ? '默认数据库' : '外部数据源' }}</h2><p>{{ isApp ? '配置后用于在多台设备间共享应用数据、插件设置、收藏和使用记录。未配置时自动使用本机存储。' : '仅用于查询第三方数据，应用产生的数据仍保存到应用数据存储中。' }}</p></div><span v-if="profile" class="pill"><Check :size="12" />已保存</span></div>
    <div class="form-grid">
      <label class="field field-wide"><span>主机地址 <b>*</b></span><input v-model="form.host" :disabled="!!busy" placeholder="127.0.0.1 或数据库域名" required maxlength="255" autocomplete="off" spellcheck="false" /></label>
      <label class="field"><span>端口 <b>*</b></span><input v-model.number="form.port" :disabled="!!busy" type="number" min="1" max="65535" required /></label>
      <label class="field full"><span>数据库名称 <b>*</b></span><input v-model="form.database" :disabled="!!busy" placeholder="填写已存在的数据库名称" required maxlength="64" autocomplete="off" spellcheck="false" /><small>{{ isApp ? '应用会自动创建和升级自己的数据表。' : '请使用仅授予查询权限的数据库账号。' }}</small></label>
      <label class="field"><span>用户名 <b>*</b></span><input v-model="form.user" :disabled="!!busy" placeholder="数据库用户名" required maxlength="128" autocomplete="off" spellcheck="false" /></label>
      <label class="field"><span>密码 <KeyRound :size="12" /></span><div class="password-input"><input v-model="form.password" :disabled="!!busy" :type="visible ? 'text' : 'password'" :placeholder="keepPassword ? '已保存，留空保持原密码' : '输入密码（可为空）'" autocomplete="new-password" maxlength="4096" @input="keepPassword = false" /><button type="button" class="icon-button" :aria-label="visible ? '隐藏密码' : '显示密码'" @click="visible = !visible"><EyeOff v-if="visible" :size="16" /><Eye v-else :size="16" /></button></div><button v-if="profile?.hasPassword && !keepPassword" type="button" class="text-button" @click="keepPassword = true; form.password = ''">保留已保存的密码</button></label>
    </div>
    <label class="tls-option"><input v-model="form.tls" type="checkbox" :disabled="!!busy" /><span><strong>启用加密连接</strong><small>验证服务器证书，适合远程数据库。</small></span><ShieldCheck :size="18" /></label>
    <div v-if="message" class="inline-message" :class="{ error }" role="status"><CircleHelp v-if="error" :size="16" /><Check v-else :size="16" />{{ message }}</div>
    <div class="form-actions"><button type="button" class="button secondary" :disabled="!!busy || !form.host || !form.user || !form.database" @click="perform('test')"><LoaderCircle v-if="busy === 'test'" class="spin" :size="15" /><PlugZap v-else :size="15" />测试连接</button><button class="button primary" type="submit" :disabled="!!busy"><LoaderCircle v-if="busy === 'save'" class="spin" :size="15" />保存并启用</button><button v-if="profile || configured" type="button" class="icon-button remove-connection" title="移除本机连接配置" aria-label="移除本机连接配置" :disabled="!!busy" @click="removing = !removing"><Trash2 :size="16" /></button></div>
    <div v-if="removing" class="remove-confirm"><span>移除本机连接配置？数据库中的数据会保留。</span><button type="button" class="button danger" :disabled="!!busy" @click="perform('remove')">确认移除</button><button type="button" class="text-button" @click="removing = false">取消</button></div>
  </form>
</template>
