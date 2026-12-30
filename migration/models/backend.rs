//! What the application in PHP does around the rows that these models insert: its events run there, in the
//! process whose connection the rows go through.

use std::sync::OnceLock;

use laravel::db::{Decode, IntoExpr, Query, Row, Value};
use laravel::model::{Column, Draft};

type Waiting<T> = std::pin::Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>;
type Bind = Box<dyn FnOnce(Query<'static>) -> Query<'static> + Send>;

/// The columns that an insert gives, under the class of PHP.
pub struct Given {
    pub class: &'static str,
    pub columns: Vec<(&'static str, Bind)>,
}

impl Given {
    pub fn new(class: &'static str) -> Self {
        Self { class, columns: Vec::new() }
    }

    pub fn put<T: Clone + Send + Into<Value<'static>> + 'static>(&mut self, name: &'static str, value: Option<&T>) {
        if let Some(value) = value.cloned() {
            self.columns.push((name, Box::new(move |query| query.bind(value))));
        }
    }
}

/// The columns that the events of PHP changed.
#[derive(Default)]
pub struct Changed {
    pub names: Vec<String>,
    pub row: Option<Row>,
}

impl Changed {
    pub fn set<M, T: Decode + IntoExpr + Clone + Send + Sync + 'static>(&self, draft: &mut Draft<M>, column: Column<M, T>, name: &str) -> laravel::Result<()> {
        if let Some(row) = self.row.as_ref().filter(|_| self.names.iter().any(|known| known == name)) {
            draft.set(column, row.try_get::<T>(name)?);
        }
        Ok(())
    }
}

/// The process that has PHP on the other side.
pub struct Backend {
    /// `saving` and `creating`.
    pub before: fn(Given) -> Waiting<Changed>,
    /// `created` and `saved`, of the row with this key.
    pub after: fn(Given) -> Waiting<()>,
}

pub static BACKEND: OnceLock<Backend> = OnceLock::new();

pub async fn before(given: Given) -> laravel::Result<Changed> {
    match BACKEND.get() {
        Some(backend) => (backend.before)(given).await,
        None => Ok(Changed::default()),
    }
}

pub async fn after(given: Given) -> laravel::Result<()> {
    match BACKEND.get() {
        Some(backend) => (backend.after)(given).await,
        None => Ok(()),
    }
}
