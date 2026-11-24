import { createApp, h, onMounted, ref } from 'vue'
import { activation, storage, unwrap, workspace } from '../sdk'
import '../sdk/plugin.css'

void activation().then(() => createApp({
  setup() {
    const note = ref('')
    const status = ref('正在读取便签…')
    const busy = ref(true)
    onMounted(async () => {
      try { note.value = unwrap(await storage.get<string>('note')) ?? ''; status.value = '' }
      catch (error) { status.value = (error as Error).message }
      finally { busy.value = false }
    })
    async function save() {
      busy.value = true
      try {
        unwrap(await storage.set('note', note.value))
        await workspace.dirty(false)
        status.value = '已保存'
      } catch (error) { status.value = (error as Error).message }
      finally { busy.value = false }
    }
    return () => h('main', { class: 'plugin-page' }, [
      h('h1', '随手记'),
      h('label', { class: 'field' }, [h('span', '便签'), h('textarea', {
        rows: 10, value: note.value, disabled: busy.value,
        onInput: (event: Event) => { note.value = (event.target as HTMLTextAreaElement).value; void workspace.dirty(true) }
      })]),
      h('button', { class: 'button primary', disabled: busy.value, onClick: save }, '保存便签'),
      h('p', { role: 'status' }, status.value)
    ])
  }
}).mount('#app'))
