// SPDX-License-Identifier: GPL-2.0-or-later
//! A WebDAV credential may be read by an OS-scheduled refresh after the first device
//! unlock. Keep the same service, account and backup eligibility as earlier releases.
use super::Unavailable;
use core_foundation::{
    base::{CFType, TCFType},
    data::CFData,
    dictionary::CFDictionary,
    string::{CFString, CFStringRef},
};
use security_framework_sys::{
    access_control::kSecAttrAccessibleAfterFirstUnlock,
    base::{
        errSecDuplicateItem as DUPLICATE, errSecItemNotFound as NOT_FOUND, errSecSuccess as SUCCESS,
    },
    item::{kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecValueData},
    keychain_item::{SecItemAdd, SecItemCopyMatching, SecItemUpdate},
};

unsafe extern "C" {
    static kSecAttrAccessible: CFStringRef;
}

type Attributes = Vec<(CFString, CFType)>;

fn constant(value: CFStringRef) -> CFString {
    // SAFETY: all callers pass non-null, process-lifetime Security framework CFString constants.
    unsafe { CFString::wrap_under_get_rule(value) }
}

fn item(account: &str) -> Attributes {
    // SAFETY: Security publishes these immutable constants for the process lifetime.
    unsafe {
        vec![
            (
                constant(kSecClass),
                constant(kSecClassGenericPassword).into_CFType(),
            ),
            (
                constant(kSecAttrService),
                CFString::from(super::SERVICE).into_CFType(),
            ),
            (
                constant(kSecAttrAccount),
                CFString::from(account).into_CFType(),
            ),
        ]
    }
}

fn protection() -> (CFString, CFType) {
    // SAFETY: both exported constants are immutable strings owned by Security.
    unsafe {
        (
            constant(kSecAttrAccessible),
            constant(kSecAttrAccessibleAfterFirstUnlock).into_CFType(),
        )
    }
}

fn update(query: &[(CFString, CFType)], changes: &[(CFString, CFType)]) -> Result<(), Unavailable> {
    let query = CFDictionary::from_CFType_pairs(query);
    let changes = CFDictionary::from_CFType_pairs(changes);
    // SAFETY: both dictionaries and their retained CF objects outlive the synchronous call.
    let status =
        unsafe { SecItemUpdate(query.as_concrete_TypeRef(), changes.as_concrete_TypeRef()) };
    if status == SUCCESS {
        Ok(())
    } else {
        Err(Unavailable)
    }
}

pub fn save(account: &str, password: &str) -> Result<(), Unavailable> {
    let query = item(account);
    // SAFETY: kSecValueData is an immutable Security constant.
    let data_key = unsafe { constant(kSecValueData) };
    let changes = vec![
        (
            data_key,
            CFData::from_buffer(password.as_bytes()).into_CFType(),
        ),
        protection(),
    ];
    let mut new_item = query.clone();
    new_item.extend_from_slice(&changes);
    let new_item = CFDictionary::from_CFType_pairs(&new_item);
    // SAFETY: Security borrows the dictionary for this call. No returned object is requested.
    let status = unsafe { SecItemAdd(new_item.as_concrete_TypeRef(), std::ptr::null_mut()) };
    match status {
        SUCCESS => Ok(()),
        DUPLICATE => update(&query, &changes),
        _ => Err(Unavailable),
    }
}

pub fn migrate(account: &str) -> Result<(), Unavailable> {
    let query = item(account);
    let mut accessible = query.clone();
    accessible.push(protection());
    let accessible = CFDictionary::from_CFType_pairs(&accessible);
    // SAFETY: Security borrows the dictionary; only the existence/status of this item is requested.
    let status =
        unsafe { SecItemCopyMatching(accessible.as_concrete_TypeRef(), std::ptr::null_mut()) };
    match status {
        SUCCESS => Ok(()),
        NOT_FOUND => update(&query, &[protection()]),
        _ => Err(Unavailable),
    }
}
