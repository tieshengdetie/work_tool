import { describe, expect, it } from 'vitest'
import { taskInfo, taskStudents } from '../plugins/question-lookup/task-data'

describe('task data queries', () => {
  it('shows release/deadline and retrain configuration without treating zero dates as real times', () => {
    const info = taskInfo({ data: { task_id: '1', correct_type: 2, task_type: 2, release_time: '2026-11-20T08:00:00+08:00', deadline: '0001-01-01T00:00:00Z', teacher_name: '测试教师', answer_publish_type: 2, is_late_submit: 0, retrain_info: { id: '9', retrain_time: '2026-11-22T08:00:00+08:00', question_type: 0, push_method: 1 } } }, '1')
    expect(info.retrainEnabled).toBe(true)
    expect(info.details).toEqual(expect.arrayContaining([
      { label: '截止时间', value: '--' }, { label: '错题重练', value: '已开启' },
      { label: '重练范围', value: '全部题型' }, { label: '推送方式', value: '个性错题' },
      { label: '批改方式', value: '打分' }, { label: '答案公布', value: '定时公布' }
    ]))
    expect(taskInfo({ data: { retrain_info: null } }, '1').retrainEnabled).toBe(false)
    expect(taskInfo({ data: { retrain_info: { id: 0, retrain_time: '0001-01-01T00:00:00Z' } } }, '1').retrainEnabled).toBe(false)
    expect(taskInfo({ data: { has_retrain: 0, retrain_info: { id: 5 } } }, '1').retrainEnabled).toBe(false)
    expect(taskInfo({ data: {} }, '1').details).toContainEqual({ label: '错题重练', value: '未返回' })
    expect(info.raw.retrain_info).toEqual({ id: '9', retrain_time: '2026-11-22T08:00:00+08:00', question_type: 0, push_method: 1 })
  })
  it('reads task classes and distinguishes the same class in different class types', () => {
    const info = taskInfo({ data: { task_id: '4145898830494307', task_name: '测试任务', class_info: [
      { id: '18446744073709551615', name: '1班', grade_name: '七年级', class_type: 0 },
      { class_id: '21', class_name: '选课班', class_type: 1 },
      { id: '21', name: '重复', class_type: 1 }, { id: '21', name: '行政班', class_type: 0 },
      { id: 'invalid', name: '无效班级' }
    ] } }, '1')
    expect(info.id).toBe('4145898830494307')
    expect(info.classes.map(item => [item.id, item.name, item.classType])).toEqual([
      ['18446744073709551615', '七年级1班', 0], ['21', '选课班', 1], ['21', '行政班', 0]
    ])
  })

  it('keeps incomplete, partially graded, ungraded, and zero score states distinct', () => {
    const { students, total } = taskStudents({ data: { student_info: { total: 5, list: [
      { student_id: '1', student_name: '测试一', submit: 1, task_status: 1, teacher_correct: 1, grade_count: 1, score_rate: 0 },
      { student_id: '2', student_name: '测试二', submit: 1, task_status: 1, teacher_correct: -1, grade_count: 2, score_rate: 0.8514 },
      { student_id: '3', student_name: '测试三', submit: 1, task_status: 0, teacher_correct: -1, grade_count: 0, score_rate: 0 },
      { student_id: '4', student_name: '测试四', submit: 0, task_status: 0, teacher_correct: -1, grade_count: 0, submit_time: '0001-01-01T00:00:00Z' },
      { student_id: '5', student_name: '测试五', submit: 1, teacher_correct: 1, score_rate: 1, submit_time: '2026-11-20T08:30:00+08:00', group_name: '一组' }
    ] } } })
    expect(total).toBe(5)
    expect(students.map(row => row.id)).toEqual(['5', '2', '1', '3', '4'])
    expect(students.find(row => row.id === '1')?.scoreRate).toBe(0)
    expect(students.find(row => row.id === '2')).toMatchObject({ scoreRate: 85.1, grading: '未批完' })
    expect(students.find(row => row.id === '3')).toMatchObject({ completed: false, scoreRate: null })
    expect(students.find(row => row.id === '4')).toMatchObject({ submitTime: '--', grading: '--', scoreRate: null })
    expect(students.find(row => row.id === '5')).toMatchObject({ grading: '已批完', group: '一组', scoreRate: 100 })
    expect(students.find(row => row.id === '5')?.submitTimestamp).toBe(Date.parse('2026-11-20T08:30:00+08:00'))
  })

  it('shows empty lists but reports unexpected API structures', () => {
    expect(taskStudents({ data: { student_info: { total: 0, list: null } } })).toEqual({ students: [], total: 0 })
    expect(() => taskStudents({ data: {} })).toThrow('缺少 student_info')
    expect(() => taskStudents({ data: { student_info: { list: {} } } })).toThrow('格式不正确')
  })
})
