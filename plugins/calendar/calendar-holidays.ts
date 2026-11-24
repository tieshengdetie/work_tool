export const holidayNames = ['元旦', '春节', '清明节', '劳动节', '端午节', '中秋节', '国庆节'] as const
export type HolidayName = typeof holidayNames[number]
export interface HolidayPeriod {
  names: HolidayName[]
  start: string
  end: string
  workdays: string[]
}
export interface HolidayYear { source: string; document: string; periods: HolidayPeriod[] }
// 仅收录已核实的国务院通知；不使用农历节日或周末推测官方放假、调休。
export const holidayYears: Record<number, HolidayYear> = {
  2025: {
    source: 'https://www.gov.cn/zhengce/zhengceku/202411/content_6986383.htm',
    document: '国办发明电〔2024〕12号',
    periods: [
      { names: ['元旦'], start: '2025-01-01', end: '2025-01-01', workdays: [] },
      { names: ['春节'], start: '2025-01-28', end: '2025-02-04', workdays: ['2025-01-26', '2025-02-08'] },
      { names: ['清明节'], start: '2025-04-04', end: '2025-04-06', workdays: [] },
      { names: ['劳动节'], start: '2025-05-01', end: '2025-05-05', workdays: ['2025-04-27'] },
      { names: ['端午节'], start: '2025-05-31', end: '2025-06-02', workdays: [] },
      { names: ['国庆节', '中秋节'], start: '2025-10-01', end: '2025-10-08', workdays: ['2025-09-28', '2025-10-11'] },
    ],
  },
  2026: {
    source: 'https://www.gov.cn/zhengce/zhengceku/202511/content_7047091.htm',
    document: '国办发明电〔2025〕7号',
    periods: [
      { names: ['元旦'], start: '2026-01-01', end: '2026-01-03', workdays: ['2026-01-04'] },
      { names: ['春节'], start: '2026-02-15', end: '2026-02-23', workdays: ['2026-02-14', '2026-02-28'] },
      { names: ['清明节'], start: '2026-04-04', end: '2026-04-06', workdays: [] },
      { names: ['劳动节'], start: '2026-05-01', end: '2026-05-05', workdays: ['2026-05-09'] },
      { names: ['端午节'], start: '2026-06-19', end: '2026-06-21', workdays: [] },
      { names: ['中秋节'], start: '2026-09-25', end: '2026-09-27', workdays: [] },
      { names: ['国庆节'], start: '2026-10-01', end: '2026-10-07', workdays: ['2026-09-20', '2026-10-10'] },
    ],
  },
  2027: {
    source: 'https://www.gov.cn/zhengce/content/202611/content_7085101.htm',
    document: '国办发明电〔2026〕10号',
    periods: [
      { names: ['元旦'], start: '2027-01-01', end: '2027-01-03', workdays: [] },
      { names: ['春节'], start: '2027-02-05', end: '2027-02-13', workdays: ['2027-01-31', '2027-02-14'] },
      { names: ['清明节'], start: '2027-04-03', end: '2027-04-05', workdays: [] },
      { names: ['劳动节'], start: '2027-05-01', end: '2027-05-05', workdays: ['2027-05-08'] },
      { names: ['端午节'], start: '2027-06-09', end: '2027-06-09', workdays: [] },
      { names: ['中秋节'], start: '2027-09-15', end: '2027-09-15', workdays: [] },
      { names: ['国庆节'], start: '2027-10-01', end: '2027-10-07', workdays: ['2027-09-26', '2027-10-09'] },
    ],
  },
}
