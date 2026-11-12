import type { PluginManifest } from './types'

// 新增内置插件：在这里注册，并在 renderer/components/PluginHost.vue 接入界面。
export const plugins: PluginManifest[] = [{
  id: 'json-tools', name: 'JSON 工具',
  description: '查看、编辑、格式化与压缩 JSON',
  category: '开发工具', icon: 'json', externalDatabase: false
}, {
  id: 'calendar', name: '日历',
  description: '查看农历、节气与法定节假日放假调休',
  category: '生活工具', icon: 'calendar', externalDatabase: false
}, {
  id: 'question-lookup', name: '题目数据查询',
  description: '查询题目处理、判题数据与学生作答图片',
  category: '数据查询', icon: 'database', externalDatabase: true
}, {
  id: 'workspace-check', name: '工作区连通检查',
  description: '检查数据保存与外部数据库查询',
  category: '框架示例', icon: 'database', externalDatabase: true
}]
export function assertPlugin(id: string): void {
  if (!plugins.some(plugin => plugin.id === id)) throw new Error('未知的内置插件')
}
