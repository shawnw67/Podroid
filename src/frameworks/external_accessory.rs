/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `ExternalAccessory.framework` — notification constants plus a minimal
//! `EAAccessoryManager`/`EAAccessory` pair.
//!
//! PomeHLE has no MFi accessories attached, so the manager reports an empty
//! `connectedAccessories` array, exactly like a real device with nothing
//! plugged in. Apps that gate features on accessory presence take the
//! "not connected" branch; apps that merely reference the classes still link.

use crate::dyld::{ConstantExports, HostConstant, HostDylib};
use crate::objc::{id, msg, msg_class, objc_classes, ClassExports};

pub const DYLIB: HostDylib = HostDylib {
    path: "/System/Library/Frameworks/ExternalAccessory.framework/ExternalAccessory",
    aliases: &[],
    class_exports: &[CLASSES],
    constant_exports: &[CONSTANTS],
    function_exports: &[],
};

const CONSTANTS: ConstantExports = &[
    (
        "_EAAccessoryDidConnectNotification",
        HostConstant::NSString("EAAccessoryDidConnectNotification"),
    ),
    (
        "_EAAccessoryDidDisconnectNotification",
        HostConstant::NSString("EAAccessoryDidDisconnectNotification"),
    ),
    ("_EAAccessoryKey", HostConstant::NSString("EAAccessoryKey")),
];

/// Per-process ExternalAccessory state.
#[derive(Default)]
pub struct State {
    /// The `+sharedAccessoryManager` singleton, if it has been created yet.
    manager: Option<id>,
}

const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation EAAccessory: NSObject
@end

@implementation EAAccessoryManager: NSObject
+ (id)sharedAccessoryManager {
    if let Some(manager) = env.framework_state.external_accessory.manager {
        return manager;
    }
    let manager: id = msg![env; this new];
    // `new` returns an owned object (retain count 1); keep it for the lifetime
    // of the process like other framework singletons in PomeHLE.
    env.framework_state.external_accessory.manager = Some(manager);
    manager
}
- (id)connectedAccessories {
    msg_class![env; NSArray array]
}
- (())registerForLocalNotifications {
    log_dbg!("[EAAccessoryManager registerForLocalNotifications]");
}
- (())unregisterForLocalNotifications {
    log_dbg!("[EAAccessoryManager unregisterForLocalNotifications]");
}
- (())showBluetoothAccessoryPickerWithNameFilter:(id)_predicate completion:(id)_completion {
    log_dbg!("[EAAccessoryManager showBluetoothAccessoryPickerWithNameFilter:completion:]");
}
@end
};
