//! 农历表与 ICU（`scripts/lunar-icu-fixture.mjs` 生成的 `fixtures/lunar-icu.json`）逐年比对。
//!
//! 两者在白名单中的年份不同，均以本项目的农历表（香港天文台数据）为准：
//! - 朔时刻落在北京时间午夜前后十几分钟，ICU 的近似算法把月初算偏一天
//!   （差异会同时体现在相邻两个月的大小上）；
//! - 1917、1922 年：早年历法采用的经度标准不同，闰月位置不同；
//! - 1987 年：闰六月（ICU 为闰七月）。
//!
//! 比对能发现压缩表抄错的情况；白名单里的年份另外断言了它们以香港天文台为准的关键日期。

use chrono::NaiveDate;
use serde::Deserialize;
use task_reminder_core::lunar::{self, MAX_YEAR, MIN_YEAR};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IcuYear {
    year: i32,
    new_year: String,
    /// 各月天数，闰月为负数。
    months: Vec<i64>,
}

/// 与 ICU 不同、以香港天文台为准的年份。
const HKO_OVERRIDES: &[i32] = &[
    1917, 1922, 1953, 1954, 1955, 1987, 1998, 2012, 2018, 2026, 2027, 2029, 2030, 2070,
];

fn table_months(year: i32) -> Vec<i64> {
    lunar::months_of(year)
        .unwrap()
        .into_iter()
        .map(|(_, leap, days)| {
            if leap {
                -i64::from(days)
            } else {
                i64::from(days)
            }
        })
        .collect()
}

#[test]
fn table_matches_icu_except_documented_years() {
    let fixture: Vec<IcuYear> =
        serde_json::from_str(include_str!("fixtures/lunar-icu.json")).unwrap();
    assert_eq!(fixture.len(), (MAX_YEAR - MIN_YEAR + 1) as usize);

    let mut differing = Vec::new();
    for icu in &fixture {
        let new_year = lunar::new_year(icu.year).unwrap().to_string();
        if new_year != icu.new_year || table_months(icu.year) != icu.months {
            differing.push(icu.year);
        }
    }
    assert_eq!(
        differing, HKO_OVERRIDES,
        "与 ICU 不同的年份变了：核实后更新农历表或白名单"
    );
}

#[test]
fn overridden_years_follow_hong_kong_observatory() {
    let ymd = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    // 朔在午夜前后：月初以朔所在的北京时间日期为准。
    assert_eq!(lunar::new_year(1954), Some(ymd(1954, 2, 3)));
    assert_eq!(lunar::new_year(2027), Some(ymd(2027, 2, 6)));
    assert_eq!(lunar::new_year(2030), Some(ymd(2030, 2, 3)));
    assert_eq!(
        lunar::lunar_to_solar(2012, 8, 1, false),
        Some(ymd(2012, 9, 16))
    );
    assert_eq!(
        lunar::lunar_to_solar(2018, 10, 1, false),
        Some(ymd(2018, 11, 8))
    );
    // 闰月位置。
    assert_eq!(lunar::leap_month(1917), Some(2));
    assert_eq!(lunar::leap_month(1922), Some(5));
    assert_eq!(lunar::leap_month(1987), Some(6));
}
