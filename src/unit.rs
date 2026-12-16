//! Handwritten factory tests over the generated Unit runner's PHP transport.
#[path = "../migration/unit/runtime.rs"]
mod runtime;

use runtime::{Application, Value};
use std::{cell::RefCell, marker::PhantomData, path::Path, rc::Rc};

/// A test or PHP adapter error.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Rust marker for an Eloquent model with a Laravel factory.
pub trait Model {
    /// Fully qualified PHP model class, for example `r"App\Models\User"`.
    const CLASS: &'static str;
}

/// One PHP session, automatically released after the test.
pub struct TestApp {
    session: Rc<RefCell<Application>>,
}

impl TestApp {
    /// Select a Laravel factory by its Eloquent model.
    pub fn factory<M: Model>(&self) -> Factory<'_, M> {
        Factory(self, PhantomData)
    }
}

/// A factory bound to the current Unit session.
pub struct Factory<'a, M>(&'a TestApp, PhantomData<M>);

/// The identity and persistence check returned by Eloquent at creation time.
#[derive(Debug)]
pub struct Created<M> {
    key: String,
    exists: bool,
    model: PhantomData<M>,
}

impl<M> Created<M> {
    /// Eloquent primary key, represented as text for integer and UUID keys.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Whether a row with this key existed immediately after creation.
    pub fn exists(&self) -> bool {
        self.exists
    }
}

impl<M: Model> Factory<'_, M> {
    /// Persist one model with its default factory state.
    ///
    /// # Errors
    /// Returns an error on factory, database or transport failure.
    pub async fn create(&self) -> Result<Created<M>> {
        let class = Value::Text(M::CLASS.as_bytes().to_vec());
        // PHP exceptions can contain the complete INSERT with private model data.
        // Report the selected factory and the transport's safe Display message.
        let reply = self
            .0
            .session
            .borrow_mut()
            .call(0, vec![class])
            .map_err(|error| format!("Factory for {} failed: {error}", M::CLASS))?;
        let Value::Array(values) = reply else {
            return Err("invalid factory reply".into());
        };
        let [
            (Value::Int(0), Value::Text(key)),
            (Value::Int(1), Value::Bool(exists)),
        ] = &values[..]
        else {
            return Err("expected model key and persistence flag".into());
        };
        Ok(Created {
            key: String::from_utf8(key.clone())?,
            exists: *exists,
            model: PhantomData,
        })
    }
}

/// Entry point used by `#[laravel_test(unit)]`.
#[doc(hidden)]
pub fn run(test: impl AsyncFnOnce(TestApp) -> Result<()>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit/manual.php");
    if std::env::var_os("UNIT_OCTANE_DIR").is_some()
        && std::env::var_os("UNIT_OCTANE_MANUAL").is_none()
    {
        return Err("start handwritten Unit tests with octane.php --manual".into());
    }
    let session = Rc::new(RefCell::new(Application::start_with(Some(&path))?));
    let result = rt.block_on(async {
        test(TestApp {
            session: session.clone(),
        })
        .await
    });
    let application = Rc::try_unwrap(session).map_err(|_| "test retained its Unit session")?;
    application.into_inner().finish()?;
    result
}
