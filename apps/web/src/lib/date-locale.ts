/** What the browser's default `Intl` locale says about dates: its locale and hour cycle. */
export type SystemDates = Pick<Intl.ResolvedDateTimeFormatOptions, 'locale' | 'hourCycle'>

/**
 * The browser's date settings. Its default locale follows the operating system as far as the
 * browser allows: Safari takes the region and the 24-hour switch, Chrome its language list.
 */
export const systemDates = (): SystemDates => new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions()

/**
 * The locale for dates and times: month and weekday names in the UI language, order and hour
 * cycle from the system. An English UI on an Austrian 24-hour system gives `en-AT-u-hc-h23`.
 */
export function dateLocale(language: string, system: SystemDates): string {
  const region = new Intl.Locale(system.locale).maximize().region
  return new Intl.Locale(language, {
    ...(region ? { region } : {}),
    ...(system.hourCycle ? { hourCycle: system.hourCycle } : {}),
  }).toString()
}
