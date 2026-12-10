use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::sync::Notify;

/// Selects which side can write a synced value after registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    Rust,
    Js,
    Shared,
}

/// The side that wrote a committed change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncSource {
    Rust,
    Js,
}

#[derive(Debug)]
pub enum SyncError {
    DuplicateName(String),
    ReadOnly,
    InvalidValue(serde_json::Error),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateName(name) => write!(f, "synced value {name:?} already exists"),
            Self::ReadOnly => f.write_str("synced value is read-only on this side"),
            Self::InvalidValue(error) => write!(f, "invalid synced value: {error}"),
        }
    }
}

impl std::error::Error for SyncError {}

type Callback = Arc<dyn Fn(&Value, SyncSource) + Send + Sync>;
type Validate = fn(Value) -> Result<Value, serde_json::Error>;

struct Data {
    current: Value,
    pending: Option<Value>,
    callback: Option<Callback>,
}

struct Slot {
    mode: SyncMode,
    data: Mutex<Data>,
    wake: Arc<Notify>,
    validate: Validate,
}

impl Slot {
    fn commit(&self, next: Value, source: SyncSource) -> Option<Value> {
        let callback = {
            let mut data = self.data.lock().unwrap();
            if data.current == next {
                return None;
            }
            data.current = next.clone();
            data.callback.clone()
        };
        if let Some(callback) = callback {
            callback(&next, source);
        }
        Some(next)
    }
}

/// Access to a named value with a JSON representation shared with JavaScript.
pub struct Synced<T> {
    slot: Arc<Slot>,
    marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Clone for Synced<T> {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot.clone(),
            marker: self.marker,
        }
    }
}

impl<T: Serialize + DeserializeOwned> Synced<T> {
    /// Read the last committed value.
    pub fn get(&self) -> Result<T, SyncError> {
        let value = self.slot.data.lock().unwrap().current.clone();
        serde_json::from_value(value).map_err(SyncError::InvalidValue)
    }

    /// Queue a replacement for the beginning of the next tick.
    pub fn set(&self, value: T) -> Result<(), SyncError> {
        if self.slot.mode == SyncMode::Js {
            return Err(SyncError::ReadOnly);
        }
        let value = serde_json::to_value(value)
            .and_then(self.slot.validate)
            .map_err(SyncError::InvalidValue)?;
        self.slot.data.lock().unwrap().pending = Some(value);
        self.slot.wake.notify_one();
        Ok(())
    }

    /// Replace the callback for this value. It runs on the instance's tick thread
    /// after a change commits. It receives the new value and which side wrote it.
    pub fn on_change(&self, callback: impl Fn(T, SyncSource) + Send + Sync + 'static) {
        self.slot.data.lock().unwrap().callback = Some(Arc::new(move |value, source| {
            if let Ok(value) = serde_json::from_value(value.clone()) {
                callback(value, source);
            }
        }));
    }

    pub fn clear_on_change(&self) {
        self.slot.data.lock().unwrap().callback = None;
    }
}

#[derive(Default)]
pub(crate) struct SyncRegistry {
    slots: BTreeMap<String, (bool, Arc<Slot>)>,
}

pub(crate) type SyncUpdate = (String, Value, bool);

impl SyncRegistry {
    pub(crate) fn register<T: Serialize + DeserializeOwned>(
        &mut self,
        name: String,
        initial: T,
        mode: SyncMode,
        wake: Arc<Notify>,
    ) -> Result<Synced<T>, SyncError> {
        if self.slots.contains_key(&name) {
            return Err(SyncError::DuplicateName(name));
        }
        fn validate<T: Serialize + DeserializeOwned>(
            value: Value,
        ) -> Result<Value, serde_json::Error> {
            serde_json::to_value(serde_json::from_value::<T>(value)?)
        }
        let validate = validate::<T>;
        let current = serde_json::to_value(initial)
            .and_then(validate)
            .map_err(SyncError::InvalidValue)?;
        let slot = Arc::new(Slot {
            mode,
            data: Mutex::new(Data {
                current,
                pending: None,
                callback: None,
            }),
            wake,
            validate,
        });
        self.slots.insert(name, (true, slot.clone()));
        slot.wake.notify_one();
        Ok(Synced {
            slot,
            marker: std::marker::PhantomData,
        })
    }

    pub(crate) fn begin_tick(&mut self) -> Vec<SyncUpdate> {
        let pending: Vec<_> = self
            .slots
            .iter_mut()
            .filter_map(|(name, (seed, slot))| {
                let mut data = slot.data.lock().unwrap();
                let next = data.pending.take();
                let seed = std::mem::take(seed);
                (seed || next.is_some()).then(|| (name.clone(), seed, slot.clone(), next))
            })
            .collect();
        pending
            .into_iter()
            .filter_map(|(name, seed, slot, next)| {
                let changed = next.and_then(|value| slot.commit(value, SyncSource::Rust));
                let value =
                    changed.or_else(|| seed.then(|| slot.data.lock().unwrap().current.clone()))?;
                Some((name, value, slot.mode != SyncMode::Rust))
            })
            .collect()
    }

    pub(crate) fn end_tick(&self, writes: Vec<(String, Value)>) -> Vec<SyncUpdate> {
        writes
            .into_iter()
            .filter_map(|(name, value)| {
                let (_, slot) = self.slots.get(&name)?;
                if slot.mode == SyncMode::Rust {
                    return None;
                }
                match (slot.validate)(value) {
                    Ok(value) => slot
                        .commit(value, SyncSource::Js)
                        .map(|value| (name, value, true)),
                    Err(error) => {
                        eprintln!("Ignoring JavaScript write to synced value {name:?}: {error}");
                        None
                    }
                }
            })
            .collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}
