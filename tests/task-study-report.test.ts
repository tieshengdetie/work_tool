import { describe, expect, it } from 'vitest'
import { filterQuestions, flattenQuestions, studentStudyReport, taskResources } from '../plugins/question-lookup/task-study-report'

describe('student task reports', () => {
  it('reads all question resources and leaves document resources visible', () => {
    expect(taskResources({ code: 1, data: { data: [
      { resource_id: '9007199254740993', resource_name: '试卷', resource_type: 1 },
      { resource_id: '21', resource_name: '题卡', resource_type: 2 },
      { resource_id: '22', resource_name: '资料', resource_type: -1, question_count: 0 },
      { resource_id: '21', resource_name: '重复题卡', resource_type: 2 }
    ] } })).toEqual([
      { id: '9007199254740993', key: '9007199254740993', name: '试卷', questionResource: true },
      { id: '21', key: '21', name: '题卡', questionResource: true },
      { id: '22', key: '22', name: '资料', questionResource: false }
    ])
    expect(taskResources({ data: { data: null } })).toEqual([])
    expect(() => taskResources({ data: {} })).toThrow('缺少')
    expect(() => taskResources({ data: { data: [{ resource_id: 'bad' }] } })).toThrow('resource_id')
  })

  it('matches shuffled children by id, includes unanswered definitions and unlisted records, and preserves full JSON', () => {
    const child = { question_id: '12', response: '[]', response_url: '[]', response_writing: '', question_classification: 0, teacher_correct: -1, score_rate: 0, score: 0, set_total_score: 0, submit: 0, redo_pending: 0, new_server_field: { retained: true } }
    const main = { question_id: '10', response: '["A"]', submit: 1, teacher_correct: 1, question_detail: { id: '10', subproblem: [{ id: '11' }, { id: '12' }, { id: '13' }] }, children_response: [child, { children_question_id: '11', response: '["B"]', submit: 1, teacher_correct: 2 }, { question_id: '14', response: 'extra record' }] }
    const report = studentStudyReport({ data: { question_info: [main], task_info: { total_question: 1 } } })
    const nodes = flattenQuestions(report.questions)
    expect(nodes.map(row => row.id)).toEqual(['10', '11', '12', '13', '14'])
    expect(nodes.map(row => row.label)).toEqual(['1', '1-1', '1-2', '1-3', '1-4'])
    expect(nodes[0].raw).toBe(main)
    expect(nodes[2].raw).toBe(child)
    expect(nodes[2].status).toBe('未提交')
    expect(nodes[2].raw?.new_server_field).toEqual({ retained: true })
    expect(nodes[3]).toMatchObject({ raw: null, status: '未返回作答' })
    expect(nodes[1].status).toBe('全对')
  })

  it('filters child ids while retaining parent context and searches standalone questions', () => {
    const report = studentStudyReport({ data: { question_info: [
      { question_id: '100', sub_question_info: [{ question_id: '201' }, { children_question_id: '202' }] },
      { question_id: '301', sub_question_info: null }
    ] } })
    const matching = filterQuestions(report.questions, ' 202 ')
    expect(matching.map(row => row.id)).toEqual(['100'])
    expect(matching[0].children.map(row => row.id)).toEqual(['202'])
    expect(matching[0].children[0].raw).toBe(report.questions[0].children[1].raw)
    expect(flattenQuestions(filterQuestions(report.questions, '100')).map(row => row.id)).toEqual(['100', '201', '202'])
    expect(filterQuestions(report.questions, '301').map(row => row.id)).toEqual(['301'])
    expect(filterQuestions(report.questions, '999')).toEqual([])
    expect(filterQuestions(report.questions, '')).toBe(report.questions)
  })

  it('handles empty and malformed reports explicitly', () => {
    expect(studentStudyReport({ data: { question_info: null } }).questions).toEqual([])
    expect(() => studentStudyReport({ data: {} })).toThrow('question_info')
    expect(() => studentStudyReport({ data: { question_info: [{}], unexpected: true } })).not.toThrow()
    expect(() => studentStudyReport({ data: { question_info: [null] } })).toThrow('对象数组')
    expect(() => studentStudyReport({ data: { question_info: [{ sub_question_info: {} }] } })).toThrow('小题作答列表')
  })
})
