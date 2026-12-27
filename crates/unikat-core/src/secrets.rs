//! What only the system's keychain may know: the tokens of the accounts.

#[cfg(any(test, feature = "test-support"))]
use std::{collections::HashMap, sync::Mutex, sync::PoisonError};

use crate::{Error, Result};

/// Keeps short secrets by name. The calls can block, for example while the
/// system asks for the password of the keychain.
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, secret: &str) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

/// The keychain of the system: Keychain on macOS, Credential Manager on
/// Windows, Secret Service on Linux.
pub struct Keychain;

/// The name all entries of Unikat have in the keychain.
const SERVICE: &str = "io.github.martinschillinger.unikat";

impl SecretStore for Keychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        read(&System, name)
    }

    fn set(&self, name: &str, secret: &str) -> Result<()> {
        write(&System, name, secret)
    }

    fn delete(&self, name: &str) -> Result<()> {
        remove(&System, name)
    }
}

/// Slots of a keychain. Each holds one short text.
trait Slots {
    fn read(&self, name: &str) -> Result<Option<String>>;
    fn write(&self, name: &str, value: &str) -> Result<()>;
    fn remove(&self, name: &str) -> Result<()>;
}

struct System;

impl System {
    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, name).map_err(failed)
    }
}

fn failed(error: keyring::Error) -> Error {
    Error::Secrets(error.to_string())
}

impl Slots for System {
    fn read(&self, name: &str) -> Result<Option<String>> {
        match self.entry(name)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    fn write(&self, name: &str, value: &str) -> Result<()> {
        self.entry(name)?.set_password(value).map_err(failed)
    }

    fn remove(&self, name: &str) -> Result<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }
}

// The Credential Manager of Windows takes at most 2560 bytes for a secret,
// which is 1280 characters in UTF-16. The token of a business account is
// longer. So a secret is cut into parts, and the slot with its name only says
// where they are. New parts never take the slots of the old ones: until the
// first slot is changed, the old secret stays whole.

/// The most UTF-16 units that go into one slot.
const PART: usize = 1200;

/// Where the parts of a secret are.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Parts {
    /// Changes between `false` and `true` with every new secret.
    second: bool,
    count: usize,
}

impl Parts {
    fn parse(head: &str) -> Option<Self> {
        let (set, count) = head.split_once(':')?;
        let second = match set {
            "a" => false,
            "b" => true,
            _ => return None,
        };
        Some(Self { second, count: count.parse().ok()? })
    }

    fn head(self) -> String {
        format!("{}:{}", if self.second { "b" } else { "a" }, self.count)
    }

    fn names(self, name: &str) -> impl Iterator<Item = String> {
        let set = if self.second { "b" } else { "a" };
        (1..=self.count).map(move |part| format!("{name}#{set}{part}"))
    }
}

fn parts(slots: &impl Slots, name: &str) -> Result<Option<Parts>> {
    slots
        .read(name)?
        .map(|head| Parts::parse(&head).ok_or_else(|| Error::Secrets("the entry is damaged".into())))
        .transpose()
}

fn read(slots: &impl Slots, name: &str) -> Result<Option<String>> {
    let Some(parts) = parts(slots, name)? else { return Ok(None) };
    let mut secret = String::new();
    for part in parts.names(name) {
        secret += &slots.read(&part)?.ok_or_else(|| Error::Secrets("a part of the entry is missing".into()))?;
    }
    Ok(Some(secret))
}

fn write(slots: &impl Slots, name: &str, secret: &str) -> Result<()> {
    // A damaged entry is of no use to anybody and is replaced.
    let old = slots.read(name)?.and_then(|head| Parts::parse(&head));
    let pieces = pieces(secret);
    let new = Parts { second: old.is_some_and(|old| !old.second), count: pieces.len() };
    for (part, piece) in new.names(name).zip(pieces) {
        slots.write(&part, piece)?;
    }
    slots.write(name, &new.head())?;
    for part in old.into_iter().flat_map(|old| old.names(name)) {
        slots.remove(&part)?;
    }
    Ok(())
}

fn remove(slots: &impl Slots, name: &str) -> Result<()> {
    // The parts go first: without them, nothing that is left is a secret.
    if let Some(parts) = slots.read(name)?.and_then(|head| Parts::parse(&head)) {
        for part in parts.names(name) {
            slots.remove(&part)?;
        }
    }
    slots.remove(name)
}

/// Cuts a secret between characters into pieces that fit a slot.
fn pieces(secret: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut start, mut units) = (0, 0);
    for (at, c) in secret.char_indices() {
        if units + c.len_utf16() > PART {
            pieces.push(&secret[start..at]);
            (start, units) = (at, 0);
        }
        units += c.len_utf16();
    }
    pieces.push(&secret[start..]);
    pieces
}

/// Keeps secrets only as long as it exists, for tests.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

#[cfg(any(test, feature = "test-support"))]
impl SecretStore for MemorySecrets {
    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap_or_else(PoisonError::into_inner).get(name).cloned())
    }

    fn set(&self, name: &str, secret: &str) -> Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keychain that refuses what Windows refuses, and fails after a number
    /// of writes if asked to.
    #[derive(Default)]
    struct Small {
        slots: Mutex<HashMap<String, String>>,
        writes_left: Mutex<Option<usize>>,
    }

    impl Slots for Small {
        fn read(&self, name: &str) -> Result<Option<String>> {
            Ok(self.slots.lock().unwrap().get(name).cloned())
        }

        fn write(&self, name: &str, value: &str) -> Result<()> {
            if let Some(left) = self.writes_left.lock().unwrap().as_mut() {
                *left = left.checked_sub(1).ok_or_else(|| Error::Secrets("locked".into()))?;
            }
            assert!(value.encode_utf16().count() * 2 <= 2560, "too long for Windows");
            self.slots.lock().unwrap().insert(name.into(), value.into());
            Ok(())
        }

        fn remove(&self, name: &str) -> Result<()> {
            self.slots.lock().unwrap().remove(name);
            Ok(())
        }
    }

    fn long(seed: u8) -> String {
        (0..5000).map(|i| char::from(b'a' + ((i + usize::from(seed)) % 26) as u8)).collect()
    }

    #[test]
    fn long_secrets_fit_and_leave_nothing_behind() {
        let slots = Small::default();
        assert_eq!(read(&slots, "a").unwrap(), None);
        for secret in [long(0), "short".into(), long(1), "ü😀".repeat(1000), String::new()] {
            write(&slots, "a", &secret).unwrap();
            assert_eq!(read(&slots, "a").unwrap(), Some(secret.clone()));
            assert_eq!(slots.slots.lock().unwrap().len(), 1 + pieces(&secret).len());
        }
        remove(&slots, "a").unwrap();
        assert!(slots.slots.lock().unwrap().is_empty());
        remove(&slots, "a").unwrap();
    }

    #[test]
    fn a_write_that_stops_halfway_keeps_the_old_secret() {
        for writes in 0..5 {
            let slots = Small::default();
            write(&slots, "a", &long(0)).unwrap();
            *slots.writes_left.lock().unwrap() = Some(writes);
            assert!(write(&slots, "a", &long(1)).is_err(), "{writes} of six writes");
            assert_eq!(read(&slots, "a").unwrap(), Some(long(0)));
            // What is left of it does not get in the way later.
            *slots.writes_left.lock().unwrap() = None;
            write(&slots, "a", "new").unwrap();
            assert_eq!(read(&slots, "a").unwrap().as_deref(), Some("new"));
        }
    }

    #[test]
    fn a_damaged_entry_is_an_error_until_it_is_replaced() {
        let slots = Small::default();
        write(&slots, "a", &long(0)).unwrap();
        slots.remove("a#a2").unwrap();
        assert!(matches!(read(&slots, "a"), Err(Error::Secrets(_))));
        slots.write("a", "nonsense").unwrap();
        assert!(matches!(read(&slots, "a"), Err(Error::Secrets(_))));
        write(&slots, "a", "new").unwrap();
        assert_eq!(read(&slots, "a").unwrap().as_deref(), Some("new"));
    }
}
