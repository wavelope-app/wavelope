//! The database (`waterway_core::store`), as gpui has it: one, open while the app runs, which
//! `cx.store()` gives anywhere there's a context.

use gpui::{App, Global};

pub use waterway_core::store::*;

struct Open(Store);

impl Global for Open {}

pub trait StoreContext {
    /// The database the app is open on.
    fn store(&self) -> &Store;
    /// Opens the app on `store` (`crate::init`).
    fn set_store(&mut self, store: Store);
}

impl StoreContext for App {
    fn store(&self) -> &Store {
        &self.global::<Open>().0
    }

    fn set_store(&mut self, store: Store) {
        self.set_global(Open(store));
    }
}
