/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! JSON writing for Foundation collections (used by P2G's iOS 7 startup).

use super::{ns_data, ns_string, ns_value::NSNumberHostObject, NSInteger, NSUInteger};
use crate::mem::MutPtr;
use crate::objc::{autorelease, id, msg, msg_class, nil, objc_classes, release, ClassExports};
use crate::Environment;
use serde_json::{Number, Value};

const NSJSONReadingMutableContainers: NSUInteger = 1 << 0;
const NSJSONReadingMutableLeaves: NSUInteger = 1 << 1;
const NSJSONReadingAllowFragments: NSUInteger = 1 << 2;

fn is_kind(env: &mut Environment, object: id, name: &str) -> bool {
    let class = env.objc.get_known_class(name, &mut env.mem);
    msg![env; object isKindOfClass:class]
}

fn value(env: &mut Environment, object: id, ancestors: &mut Vec<id>) -> Option<Value> {
    if object == nil || ancestors.len() >= 128 || ancestors.contains(&object) {
        return None;
    }
    if is_kind(env, object, "NSNull") {
        return Some(Value::Null);
    }
    if is_kind(env, object, "NSString") {
        return Some(Value::String(
            ns_string::to_rust_string(env, object).into_owned(),
        ));
    }
    if is_kind(env, object, "NSNumber") {
        let number = env.objc.borrow::<NSNumberHostObject>(object);
        return Some(match number {
            NSNumberHostObject::Bool(b) => Value::Bool(*b),
            NSNumberHostObject::UnsignedLongLong(n) => Value::Number((*n).into()),
            NSNumberHostObject::UnsignedInt(n) => Value::Number((*n).into()),
            NSNumberHostObject::UnsignedShort(n) => Value::Number((*n).into()),
            NSNumberHostObject::Float(n) => Value::Number(Number::from_f64(*n as f64)?),
            NSNumberHostObject::Double(n) => Value::Number(Number::from_f64(*n)?),
            _ => Value::Number(number.as_long_long().into()),
        });
    }
    ancestors.push(object);
    let result = if is_kind(env, object, "NSArray") {
        let count: NSUInteger = msg![env; object count];
        (0..count)
            .map(|i| {
                let child: id = msg![env; object objectAtIndex:i];
                value(env, child, ancestors)
            })
            .collect::<Option<Vec<_>>>()
            .map(Value::Array)
    } else if is_kind(env, object, "NSDictionary") {
        let keys: id = msg![env; object keyEnumerator];
        let mut pairs = serde_json::Map::new();
        let mut valid = true;
        loop {
            let key: id = msg![env; keys nextObject];
            if key == nil {
                break;
            }
            if !is_kind(env, key, "NSString") {
                valid = false;
                break;
            }
            let child: id = msg![env; object objectForKey:key];
            let Some(child) = value(env, child, ancestors) else {
                valid = false;
                break;
            };
            pairs.insert(ns_string::to_rust_string(env, key).into_owned(), child);
        }
        valid.then_some(Value::Object(pairs))
    } else {
        None
    };
    ancestors.pop();
    result
}

fn document(env: &mut Environment, object: id) -> Option<Value> {
    let value = value(env, object, &mut Vec::new())?;
    matches!(value, Value::Array(_) | Value::Object(_)).then_some(value)
}

fn objc_from_value(env: &mut Environment, val: &Value, options: NSUInteger) -> id {
    let mutable_containers = (options & NSJSONReadingMutableContainers) != 0;
    let mutable_leaves = (options & NSJSONReadingMutableLeaves) != 0;
    match val {
        Value::Null => {
            let null_obj: id = msg_class![env; NSNull null];
            let _: id = msg![env; null_obj retain];
            null_obj
        }
        Value::Bool(b) => {
            let num: id = msg_class![env; NSNumber alloc];
            msg![env; num initWithBool:(*b)]
        }
        Value::Number(n) => {
            let num: id = msg_class![env; NSNumber alloc];
            if let Some(i) = n.as_i64() {
                msg![env; num initWithLongLong:i]
            } else if let Some(u) = n.as_u64() {
                msg![env; num initWithUnsignedLongLong:u]
            } else {
                msg![env; num initWithDouble:(n.as_f64().unwrap_or(0.0))]
            }
        }
        Value::String(s) => {
            let s_obj = ns_string::from_rust_string(env, s.clone());
            if mutable_leaves {
                let mut_s: id = msg![env; s_obj mutableCopy];
                release(env, s_obj);
                mut_s
            } else {
                s_obj
            }
        }
        Value::Array(items) => {
            let arr: id = msg_class![env; NSMutableArray alloc];
            let arr: id = msg![env; arr initWithCapacity:(items.len() as NSUInteger)];
            for item in items {
                let child = objc_from_value(env, item, options);
                () = msg![env; arr addObject:child];
                release(env, child);
            }
            if mutable_containers {
                arr
            } else {
                let imm: id = msg![env; arr copy];
                release(env, arr);
                imm
            }
        }
        Value::Object(map) => {
            let dict: id = msg_class![env; NSMutableDictionary alloc];
            let dict: id = msg![env; dict initWithCapacity:(map.len() as NSUInteger)];
            for (k, v) in map {
                let key = ns_string::from_rust_string(env, k.clone());
                let child = objc_from_value(env, v, options);
                () = msg![env; dict setObject:child forKey:key];
                release(env, key);
                release(env, child);
            }
            if mutable_containers {
                dict
            } else {
                let imm: id = msg![env; dict copy];
                release(env, dict);
                imm
            }
        }
    }
}

fn write_json_error(env: &mut Environment, error: MutPtr<id>) {
    if !error.is_null() {
        let domain = ns_string::get_static_str(env, "NSCocoaErrorDomain");
        let code: NSInteger = 3840;
        let failure: id = msg_class![env; NSError errorWithDomain:domain code:code userInfo:nil];
        env.mem.write(error, failure);
    }
}

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation NSJSONSerialization: NSObject
+ (bool)isValidJSONObject:(id)object {
    document(env, object).is_some()
}

+ (id)dataWithJSONObject:(id)object options:(NSUInteger)options error:(MutPtr<id>)error {
    let bytes = document(env, object).and_then(|value| {
        if options & 1 != 0 {
            serde_json::to_vec_pretty(&value).ok()
        } else {
            serde_json::to_vec(&value).ok()
        }
    });
    let Some(bytes) = bytes else {
        write_json_error(env, error);
        return nil;
    };
    let length: NSUInteger = bytes.len().try_into().unwrap();
    let buffer = env.mem.alloc(length);
    env.mem.bytes_at_mut(buffer.cast(), length).copy_from_slice(&bytes);
    msg_class![env; NSData dataWithBytesNoCopy:buffer length:length]
}

+ (id)JSONObjectWithData:(id)data options:(NSUInteger)options error:(MutPtr<id>)error {
    if data == nil {
        write_json_error(env, error);
        return nil;
    }
    let slice = ns_data::to_rust_slice(env, data).to_vec();
    let parsed: Value = match serde_json::from_slice(&slice) {
        Ok(v) => v,
        Err(e) => {
            log_dbg!("NSJSONSerialization parse error: {}", e);
            write_json_error(env, error);
            return nil;
        }
    };
    let allow_fragments = (options & NSJSONReadingAllowFragments) != 0;
    if !allow_fragments && !matches!(parsed, Value::Array(_) | Value::Object(_)) {
        write_json_error(env, error);
        return nil;
    }
    if !error.is_null() {
        env.mem.write(error, nil);
    }
    let obj = objc_from_value(env, &parsed, options);
    autorelease(env, obj)
}
@end
};
