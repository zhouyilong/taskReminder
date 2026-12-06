// 用 ICU（Node 的 Intl 中国历法）逐日生成 1900–2100 年农历数据，作为 crates/core 农历表的比对参照。
// 用法：node scripts/lunar-icu-fixture.mjs > crates/core/tests/fixtures/lunar-icu.json
// 每年：newYear 为正月初一（公历），months 按先后列出各月天数，闰月记为负数。
const format = new Intl.DateTimeFormat("en-u-ca-chinese", {
  timeZone: "UTC",
  year: "numeric",
  month: "numeric",
  day: "numeric"
});
const years = new Map();
for (let t = Date.UTC(1900, 0, 1); t <= Date.UTC(2101, 2, 1); t += 86_400_000) {
  const parts = Object.fromEntries(format.formatToParts(new Date(t)).map(part => [part.type, part.value]));
  const year = Number(parts.relatedYear);
  if (year < 1900 || year > 2100) continue;
  const month = Number.parseInt(parts.month, 10);
  const leap = parts.month.endsWith("bis");
  const day = Number(parts.day);
  if (!years.has(year)) years.set(year, { year, newYear: new Date(t).toISOString().slice(0, 10), months: [] });
  const entry = years.get(year);
  const last = entry.months.at(-1);
  if (!last || last.month !== month || last.leap !== leap) entry.months.push({ month, leap, days: 0 });
  entry.months.at(-1).days = Math.max(entry.months.at(-1).days, day);
}
const rows = [...years.values()].map(({ year, newYear, months }) => ({
  year,
  newYear,
  months: months.map(m => (m.leap ? -m.days : m.days))
}));
process.stdout.write(`[\n${rows.map(row => `  ${JSON.stringify(row)}`).join(",\n")}\n]\n`);
