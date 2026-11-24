declare module 'lunar-javascript' {
  interface LunarDate {
    getDay(): number
    getMonthInChinese(): string
    getDayInChinese(): string
    getYearInGanZhi(): string
    getYearShengXiao(): string
    getFestivals(): string[]
    getJieQi(): string
    getDayYi(): string[]
    getDayJi(): string[]
  }
  export const Solar: { fromYmd(year: number, month: number, day: number): { getLunar(): LunarDate; getFestivals(): string[] } }
}
