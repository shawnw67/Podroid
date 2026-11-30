/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `NSDateFormatter`.
//!
//! Resources:
//! - Apple's [Introduction to Data Formatting Programming Guide For Cocoa](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/DataFormatting/DataFormatting.html)
//! - [Unicode Technical Standard #35](https://unicode.org/reports/tr35/tr35-10.html#Date_Format_Patterns)

use crate::frameworks::core_foundation::time::CFAbsoluteTimeGetGregorianDate;
use crate::frameworks::foundation::{ns_string, NSInteger, NSTimeInterval};
use crate::objc::{
    autorelease, id, msg, msg_class, nil, objc_classes, todo_objc_setter, ClassExports, HostObject,
    NSZonePtr,
};

// Parse the numeric Gregorian patterns supported by stringFromDate below.
fn parse_numeric_date(format: &str, input: &str) -> Option<f64> {
    let mut parts = [2001_i64, 1, 1, 0, 0, 0];
    let mut f = format.as_bytes();
    let mut s = input.as_bytes();
    while !f.is_empty() {
        let token = [
            (b"yyyy".as_slice(), 0),
            (b"YYYY", 0),
            (b"MM", 1),
            (b"dd", 2),
            (b"HH", 3),
            (b"mm", 4),
            (b"ss", 5),
        ]
        .into_iter()
        .find(|(pattern, _)| f.starts_with(pattern));
        if let Some((pattern, index)) = token {
            let digits = s.get(..pattern.len())?;
            if !digits.iter().all(u8::is_ascii_digit) {
                return None;
            }
            parts[index] = std::str::from_utf8(digits).ok()?.parse().ok()?;
            f = &f[pattern.len()..];
            s = &s[pattern.len()..];
        } else {
            if f[0].is_ascii_alphabetic() || s.first() != Some(&f[0]) {
                return None;
            }
            f = &f[1..];
            s = &s[1..];
        }
    }
    if !s.is_empty() {
        return None;
    }
    let [year, month, day, hour, minute, second] = parts;
    if year < 1 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > lengths[(month - 1) as usize] {
        return None;
    }
    let years = year - 1;
    let days = years * 365 + years / 4 - years / 100
        + years / 400
        + lengths[..(month - 1) as usize].iter().sum::<i64>()
        + day
        - 1;
    let epoch_days = 2000 * 365 + 2000 / 4 - 2000 / 100 + 2000 / 400;
    Some(((days - epoch_days) * 86400 + hour * 3600 + minute * 60 + second) as f64)
}

#[cfg(test)]
mod tests {
    use super::parse_numeric_date;

    #[test]
    fn parses_numeric_dates_and_rejects_invalid_values() {
        assert_eq!(
            parse_numeric_date("yyyyMMddHHmmss", "20010101000000"),
            Some(0.0)
        );
        assert_eq!(
            parse_numeric_date("yyyy-MM-dd", "2000-02-29"),
            Some(-26_524_800.0)
        );
        assert_eq!(parse_numeric_date("yyyy-MM-dd", "2001-02-29"), None);
        assert_eq!(parse_numeric_date("yyyyMMdd", "2001010x"), None);
    }
}

struct NSDateFormatterHostObject {
    date_format: Option<id>,
}
impl HostObject for NSDateFormatterHostObject {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSDateFormatter: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::new(NSDateFormatterHostObject {
        date_format: None,
    });
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

- (())setDateFormat:(id)format { // NSString *
    let date_format: id = msg![env; format copy];
    env.objc.borrow_mut::<NSDateFormatterHostObject>(this).date_format = Some(date_format);
}

- (())setFormatterBehavior:(NSInteger)behavior {
    // Only the "10.4+" behavior (format patterns from Unicode Technical
    // Standard #35, which is what's implemented here) exists on iPhone OS.
    // NSDateFormatterBehaviorDefault (0) means the same thing.
    const NS_DATE_FORMATTER_BEHAVIOR_10_4: NSInteger = 1040;
    if behavior != 0 && behavior != NS_DATE_FORMATTER_BEHAVIOR_10_4 {
        log!("TODO: [(NSDateFormatter*){:?} setFormatterBehavior:{}]", this, behavior);
    }
}

- (())setTimeZone:(id)time_zone {
    todo_objc_setter!(this, time_zone);
}

- (())setCalendar:(id)calendar {
    // Date formatting currently uses the Gregorian calendar.
    todo_objc_setter!(this, calendar);
}

- (id)dateFromString:(id)string {
    if string == nil { return nil; }
    let format = env.objc.borrow::<NSDateFormatterHostObject>(this).date_format;
    let Some(format) = format else { return nil; };
    let format = ns_string::to_rust_string(env, format);
    let input = ns_string::to_rust_string(env, string);
    match parse_numeric_date(&format, &input) {
        Some(seconds) => msg_class![env; NSDate dateWithTimeIntervalSinceReferenceDate:seconds],
        None => nil,
    }
}

- (id)stringFromDate:(id)date {
    let &NSDateFormatterHostObject {
        date_format
    } = env.objc.borrow(this);
    let mut format = ns_string::to_rust_string(env, date_format.unwrap()).to_string().clone();
    log_dbg!("date_format before: {:?}", format);

    let ti: NSTimeInterval = msg![env; date timeIntervalSinceReferenceDate];
    let greg_date = CFAbsoluteTimeGetGregorianDate(env, ti, nil);
    let year = greg_date.year;
    let month = greg_date.month;
    let day = greg_date.day;
    let hour = greg_date.hours;
    let minute = greg_date.minutes;
    let second = greg_date.seconds;

    format = format.replace("yyyy", format!("{year:04}").as_str());
    format = format.replace("YYYY", format!("{year:04}").as_str());
    format = format.replace("MM", format!("{month:02}").as_str());
    format = format.replace("dd", format!("{day:02}").as_str());
    format = format.replace("HH", format!("{hour:02}").as_str());
    format = format.replace("mm", format!("{minute:02}").as_str());
    format = format.replace("ss", format!("{second:02}").as_str());

    for c in format.chars() {
        if let pattern @ ('A'..='Z' | 'a'..='z') = c {
            unimplemented!("date string contains unsubstituted format pattern: {pattern}");
        }
    }
    log_dbg!("date_format after: {:?}", format);

    let res = ns_string::from_rust_string(env, format);
    autorelease(env, res)
}

@end

};
