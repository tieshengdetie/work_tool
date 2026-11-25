import { defineComponent, h, onMounted, ref } from 'vue'
import Root from './components/QuestionLookup.vue'
import { mount } from '../sdk/mount'
import { loadEnvironment } from './query-environment'

const Entry = defineComponent({
  inheritAttrs: false,
  setup(_, { attrs }) {
    const loaded = ref(false)
    onMounted(async () => {
      await loadEnvironment()
      loaded.value = true
    })
    return () => loaded.value
      ? h(Root, attrs)
      : h('main', { class: 'plugin-page' }, [h('p', { role: 'status' }, '正在读取查询环境…')])
  },
})
void mount(Entry)
