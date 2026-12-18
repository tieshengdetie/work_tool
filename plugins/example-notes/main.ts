import { createApp, h, onMounted, ref } from 'vue'
import { activation, storage, unwrap, workspace } from '../sdk'
import { Save, StickyNote } from '@lucide/vue'
import '../sdk/plugin.css'
import './notes.css'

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
    return () => h('main', { class: 'plugin-page notes-page' }, [
      h('header', { class: 'page-heading' }, [
        h('h1', [h(StickyNote, { size: 21 }), '随手记']),
        h('button', { class: 'button primary', disabled: busy.value, onClick: save }, [h(Save, { size: 15 }), '保存便签']),
      ]),
      h('section', { class: 'card notes-editor' }, [
        h('textarea', {
          'aria-label': '便签', placeholder: '写下想法…', rows: 10, value: note.value, disabled: busy.value,
          onInput: (event: Event) => {
            note.value = (event.target as HTMLTextAreaElement).value
            status.value = '未保存'
            void workspace.dirty(true)
          },
        }),
        h('footer', [
          h('p', { role: 'status', class: { unsaved: status.value === '未保存' } }, status.value),
          h('span', `${note.value.length} 字符`),
        ]),
      ]),
    ])
  }
}).mount('#app'))
