//! 农历（1900–2100 年）与公历互转，供“每年农历某月某日”的循环提醒使用（v3.2.0）。
//!
//! 数据为常用的农历压缩表，以香港天文台公布的农历为准。每年一个数：
//! - 低 4 位：闰哪个月（0 表示无闰月）；
//! - `0x8000 >> (月 - 1)`：该月为大月（30 天），否则为小月（29 天）；
//! - `0x10000`：闰月为大月。
//!
//! 与 ICU（`Intl` 中国历法）逐年比对时有 14 个年份不同，均以本表为准：其中 11 个是朔时刻
//! 落在北京时间午夜前后十几分钟、ICU 近似算法算偏一天所致（如 2027 年春节为 2 月 6 日）；
//! 另外 3 个是闰月位置不同（1917、1922 年早年采用的经度标准不同，1987 年为闰六月）。
//! 比对见 `crates/core/tests/lunar_icu.rs`。

use std::sync::OnceLock;

use chrono::{Duration, NaiveDate};

pub const MIN_YEAR: i32 = 1900;
pub const MAX_YEAR: i32 = 2100;

#[rustfmt::skip]
const LUNAR_INFO: [u32; 201] = [
    0x04bd8, 0x04ae0, 0x0a570, 0x054d5, 0x0d260, 0x0d950, 0x16554, 0x056a0, 0x09ad0, 0x055d2,  // 1900–1909
    0x04ae0, 0x0a5b6, 0x0a4d0, 0x0d250, 0x1d255, 0x0b540, 0x0d6a0, 0x0ada2, 0x095b0, 0x14977,  // 1910–1919
    0x04970, 0x0a4b0, 0x0b4b5, 0x06a50, 0x06d40, 0x1ab54, 0x02b60, 0x09570, 0x052f2, 0x04970,  // 1920–1929
    0x06566, 0x0d4a0, 0x0ea50, 0x16a95, 0x05ad0, 0x02b60, 0x186e3, 0x092e0, 0x1c8d7, 0x0c950,  // 1930–1939
    0x0d4a0, 0x1d8a6, 0x0b550, 0x056a0, 0x1a5b4, 0x025d0, 0x092d0, 0x0d2b2, 0x0a950, 0x0b557,  // 1940–1949
    0x06ca0, 0x0b550, 0x15355, 0x04da0, 0x0a5b0, 0x14573, 0x052b0, 0x0a9a8, 0x0e950, 0x06aa0,  // 1950–1959
    0x0aea6, 0x0ab50, 0x04b60, 0x0aae4, 0x0a570, 0x05260, 0x0f263, 0x0d950, 0x05b57, 0x056a0,  // 1960–1969
    0x096d0, 0x04dd5, 0x04ad0, 0x0a4d0, 0x0d4d4, 0x0d250, 0x0d558, 0x0b540, 0x0b6a0, 0x195a6,  // 1970–1979
    0x095b0, 0x049b0, 0x0a974, 0x0a4b0, 0x0b27a, 0x06a50, 0x06d40, 0x0af46, 0x0ab60, 0x09570,  // 1980–1989
    0x04af5, 0x04970, 0x064b0, 0x074a3, 0x0ea50, 0x06b58, 0x05ac0, 0x0ab60, 0x096d5, 0x092e0,  // 1990–1999
    0x0c960, 0x0d954, 0x0d4a0, 0x0da50, 0x07552, 0x056a0, 0x0abb7, 0x025d0, 0x092d0, 0x0cab5,  // 2000–2009
    0x0a950, 0x0b4a0, 0x0baa4, 0x0ad50, 0x055d9, 0x04ba0, 0x0a5b0, 0x15176, 0x052b0, 0x0a930,  // 2010–2019
    0x07954, 0x06aa0, 0x0ad50, 0x05b52, 0x04b60, 0x0a6e6, 0x0a4e0, 0x0d260, 0x0ea65, 0x0d530,  // 2020–2029
    0x05aa0, 0x076a3, 0x096d0, 0x04afb, 0x04ad0, 0x0a4d0, 0x1d0b6, 0x0d250, 0x0d520, 0x0dd45,  // 2030–2039
    0x0b5a0, 0x056d0, 0x055b2, 0x049b0, 0x0a577, 0x0a4b0, 0x0aa50, 0x1b255, 0x06d20, 0x0ada0,  // 2040–2049
    0x14b63, 0x09370, 0x049f8, 0x04970, 0x064b0, 0x168a6, 0x0ea50, 0x06b20, 0x1a6c4, 0x0aae0,  // 2050–2059
    0x092e0, 0x0d2e3, 0x0c960, 0x0d557, 0x0d4a0, 0x0da50, 0x05d55, 0x056a0, 0x0a6d0, 0x055d4,  // 2060–2069
    0x052d0, 0x0a9b8, 0x0a950, 0x0b4a0, 0x0b6a6, 0x0ad50, 0x055a0, 0x0aba4, 0x0a5b0, 0x052b0,  // 2070–2079
    0x0b273, 0x06930, 0x07337, 0x06aa0, 0x0ad50, 0x14b55, 0x04b60, 0x0a570, 0x054e4, 0x0d160,  // 2080–2089
    0x0e968, 0x0d520, 0x0daa0, 0x16aa6, 0x056d0, 0x04ae0, 0x0a9d4, 0x0a2d0, 0x0d150, 0x0f252,  // 2090–2099
    0x0d520, // 2100
];

/// 农历日期；`year` 为农历年对应的公历年（正月初一所在的公历年）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LunarDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub is_leap: bool,
}

fn info(year: i32) -> Option<u32> {
    (MIN_YEAR..=MAX_YEAR)
        .contains(&year)
        .then(|| LUNAR_INFO[(year - MIN_YEAR) as usize])
}

/// 当年闰哪个月；无闰月或超出范围时为 None。
pub fn leap_month(year: i32) -> Option<u32> {
    let month = info(year)? & 0xf;
    (month != 0).then_some(month)
}

/// 某月的天数（29 或 30）；`is_leap` 为闰月。月份无效、当年没有该闰月或超出范围时为 None。
pub fn month_days(year: i32, month: u32, is_leap: bool) -> Option<u32> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let value = info(year)?;
    if is_leap {
        if value & 0xf != month {
            return None;
        }
        return Some(if value & 0x10000 != 0 { 30 } else { 29 });
    }
    Some(if value & (0x8000 >> (month - 1)) != 0 {
        30
    } else {
        29
    })
}

/// 一年中按先后顺序排列的各月：`(月, 是否闰月, 天数)`，闰月紧跟在同名常规月之后。
pub fn months_of(year: i32) -> Option<Vec<(u32, bool, u32)>> {
    let leap = leap_month(year);
    let mut months = Vec::with_capacity(13);
    for month in 1..=12 {
        months.push((month, false, month_days(year, month, false)?));
        if leap == Some(month) {
            months.push((month, true, month_days(year, month, true)?));
        }
    }
    Some(months)
}

fn year_days(year: i32) -> Option<i64> {
    Some(
        months_of(year)?
            .iter()
            .map(|(_, _, days)| i64::from(*days))
            .sum(),
    )
}

/// 1900–2101 年各年正月初一（最后一项是 2100 年的结束边界）。
fn new_years() -> &'static [NaiveDate] {
    static TABLE: OnceLock<Vec<NaiveDate>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut date = NaiveDate::from_ymd_opt(1900, 1, 31).expect("1900 年春节");
        let mut table = Vec::with_capacity(LUNAR_INFO.len() + 1);
        for year in MIN_YEAR..=MAX_YEAR {
            table.push(date);
            date += Duration::days(year_days(year).expect("年份在表内"));
        }
        table.push(date);
        table
    })
}

/// 农历年的正月初一；超出范围时为 None。
pub fn new_year(year: i32) -> Option<NaiveDate> {
    info(year)?;
    Some(new_years()[(year - MIN_YEAR) as usize])
}

/// 农历转公历；日期不存在（如小月三十、当年没有该闰月）或超出范围时为 None。
pub fn lunar_to_solar(year: i32, month: u32, day: u32, is_leap: bool) -> Option<NaiveDate> {
    let days = month_days(year, month, is_leap)?;
    if day < 1 || day > days {
        return None;
    }
    let mut date = new_year(year)?;
    for (m, leap, len) in months_of(year)? {
        if m == month && leap == is_leap {
            return Some(date + Duration::days(i64::from(day) - 1));
        }
        date += Duration::days(i64::from(len));
    }
    None
}

/// 公历转农历；早于 1900 年春节或晚于 2100 年农历年末时为 None。
pub fn solar_to_lunar(date: NaiveDate) -> Option<LunarDate> {
    let table = new_years();
    if date < table[0] || date >= table[table.len() - 1] {
        return None;
    }
    let index = table.partition_point(|start| *start <= date) - 1;
    let year = MIN_YEAR + index as i32;
    let mut offset = (date - table[index]).num_days();
    for (month, is_leap, len) in months_of(year)? {
        if offset < i64::from(len) {
            return Some(LunarDate {
                year,
                month,
                day: offset as u32 + 1,
                is_leap,
            });
        }
        offset -= i64::from(len);
    }
    None
}

const MONTH_NAMES: [&str; 12] = [
    "正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月",
];
const DAY_TENS: [&str; 4] = ["初", "十", "廿", "三"];
const DAY_UNITS: [&str; 10] = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

/// 农历月名，如“正月”“闰六月”“腊月”；月份无效时返回空字符串。
pub fn month_name(month: u32, is_leap: bool) -> String {
    match MONTH_NAMES.get((month as usize).wrapping_sub(1)) {
        Some(name) if is_leap => format!("闰{}", name),
        Some(name) => name.to_string(),
        None => String::new(),
    }
}

/// 农历日名，如“初一”“十五”“廿三”“三十”；日期无效时返回空字符串。
pub fn day_name(day: u32) -> String {
    match day {
        10 => "初十".to_string(),
        20 => "二十".to_string(),
        30 => "三十".to_string(),
        1..=29 => format!(
            "{}{}",
            DAY_TENS[(day / 10) as usize],
            DAY_UNITS[(day % 10 + 9) as usize % 10]
        ),
        _ => String::new(),
    }
}

impl LunarDate {
    /// 如“八月十五”“闰六月初一”。
    pub fn label(&self) -> String {
        format!(
            "{}{}",
            month_name(self.month, self.is_leap),
            day_name(self.day)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn known_new_years_and_leap_months() {
        assert_eq!(new_year(1900), Some(ymd(1900, 1, 31)));
        assert_eq!(new_year(2026), Some(ymd(2026, 2, 17)));
        // 朔在北京时间 2027-02-06 23:56，春节是 2 月 6 日（ICU 算作 7 日）。
        assert_eq!(new_year(2027), Some(ymd(2027, 2, 6)));
        assert_eq!(new_year(2030), Some(ymd(2030, 2, 3)));
        assert_eq!(leap_month(2025), Some(6));
        assert_eq!(leap_month(2023), Some(2));
        assert_eq!(leap_month(1987), Some(6));
        assert_eq!(leap_month(2026), None);
        assert_eq!(new_year(1899), None);
        assert_eq!(new_year(2101), None);
    }

    #[test]
    fn converts_both_ways() {
        assert_eq!(lunar_to_solar(2025, 6, 1, true), Some(ymd(2025, 7, 25)));
        assert_eq!(lunar_to_solar(2025, 7, 1, false), Some(ymd(2025, 8, 23)));
        assert_eq!(lunar_to_solar(2026, 8, 15, false), Some(ymd(2026, 9, 25)));
        assert_eq!(
            solar_to_lunar(ymd(2025, 7, 25)),
            Some(LunarDate {
                year: 2025,
                month: 6,
                day: 1,
                is_leap: true
            })
        );
        // 公历年初仍属上一个农历年。
        assert_eq!(
            solar_to_lunar(ymd(2026, 2, 16)),
            Some(LunarDate {
                year: 2025,
                month: 12,
                day: 29,
                is_leap: false
            })
        );
        assert_eq!(lunar_to_solar(2026, 6, 1, true), None, "2026 年没有闰六月");
        assert_eq!(month_days(2026, 1, false), Some(30));
        assert_eq!(lunar_to_solar(2026, 2, 30, false), None, "小月没有三十");
        assert_eq!(solar_to_lunar(ymd(1900, 1, 30)), None);
    }

    #[test]
    fn every_day_in_range_round_trips() {
        let table = new_years();
        let mut date = table[0];
        let mut previous: Option<LunarDate> = None;
        while date < table[table.len() - 1] {
            let lunar = solar_to_lunar(date).unwrap();
            assert_eq!(
                lunar_to_solar(lunar.year, lunar.month, lunar.day, lunar.is_leap),
                Some(date)
            );
            if let Some(prev) = previous {
                let continues = lunar.day == prev.day + 1;
                assert!(continues || lunar.day == 1, "{date} 不连续");
            }
            previous = Some(lunar);
            date += Duration::days(1);
        }
        assert_eq!(previous.map(|p| p.year), Some(MAX_YEAR));
    }

    #[test]
    fn chinese_names() {
        assert_eq!(month_name(1, false), "正月");
        assert_eq!(month_name(6, true), "闰六月");
        assert_eq!(month_name(12, false), "腊月");
        assert_eq!(month_name(13, false), "");
        let names: Vec<String> = [1, 9, 10, 11, 15, 19, 20, 21, 23, 29, 30]
            .iter()
            .map(|d| day_name(*d))
            .collect();
        assert_eq!(
            names,
            [
                "初一", "初九", "初十", "十一", "十五", "十九", "二十", "廿一", "廿三", "廿九",
                "三十"
            ]
        );
        assert_eq!(day_name(0), "");
        let date = LunarDate {
            year: 2026,
            month: 8,
            day: 15,
            is_leap: false,
        };
        assert_eq!(date.label(), "八月十五");
    }
}
