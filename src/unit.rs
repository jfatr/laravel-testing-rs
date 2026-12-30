//! Handwritten factory tests over the generated Unit runner's PHP transport.
// The translated suites use the rest of it.
#[allow(dead_code)]
#[path = "../migration/unit/runtime.rs"]
mod runtime;

#[doc(hidden)]
pub use runtime::page_host;
use runtime::{Application, Value};
use std::{cell::RefCell, marker::PhantomData, path::Path, rc::Rc};

/// Held while a process starts that other cases of this one may outlive.
///
/// macOS has no pipe that is closed on `exec` from the start. A process that starts at that moment gets the pipes
/// of the other, and the case of a PHP process that stopped would wait for its answer as long as a browser has them.
#[doc(hidden)]
pub fn starting() -> std::sync::MutexGuard<'static, ()> {
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    STARTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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

#[cfg(test)]
mod tests {
    use super::runtime::{Application, Value, Value::*};

    #[test]
    fn floats_print_as_php_prints_them() {
        // PHP 8's (string) of each, precision 14.
        for (number, php) in [
            (1.5, "1.5"),
            (1.0, "1"),
            (0.00001, "1.0E-5"),
            (1e20, "1.0E+20"),
            (0.1 + 0.2, "0.3"),
            (123456789012345678.0, "1.2345678901235E+17"),
            (-0.0, "-0"),
            (1e14, "1.0E+14"),
            (1e13, "10000000000000"),
            (0.0001, "0.0001"),
            (99999999999999.5, "1.0E+14"),
            (-2.25, "-2.25"),
        ] {
            assert_eq!(super::runtime::php_float(number), php, "{number}");
        }
    }

    fn text(s: &str) -> Value {
        Text(s.as_bytes().to_vec())
    }

    fn list(items: Vec<Value>) -> Value {
        Array(
            items
                .into_iter()
                .enumerate()
                .map(|(i, v)| (Int(i as i64), v))
                .collect(),
        )
    }

    fn native(op: &str, args: Vec<Value>) -> Option<Value> {
        Application::native(op, &args)
    }

    #[test]
    fn in_array_answers_only_what_php_8_decides_without_numeric_strings() {
        assert_eq!(
            native("contains", vec![Null, list(vec![Int(0), Null]), Bool(true)]),
            Some(Bool(true))
        );
        assert_eq!(
            native("contains", vec![Int(1), list(vec![text("1")]), Bool(true)]),
            Some(Bool(false))
        );
        assert_eq!(
            native("contains", vec![text("abc"), list(vec![Int(0)])]),
            Some(Bool(false))
        );
        assert_eq!(
            native("contains", vec![text("abc"), list(vec![Bool(true)])]),
            Some(Bool(true))
        );
        assert_eq!(
            native("contains", vec![Int(0), list(vec![Null])]),
            Some(Bool(true))
        );
        assert_eq!(
            native("contains", vec![text(""), list(vec![Null])]),
            Some(Bool(true))
        );
        // "1" == "01" is numeric: PHP decides.
        assert_eq!(
            native("contains", vec![text("1"), list(vec![text("01")])]),
            None
        );
        assert_eq!(
            native("contains", vec![Int(1), list(vec![Float(1.0)])]),
            None
        );
        assert_eq!(
            native("contains", vec![list(vec![]), list(vec![]), Bool(true)]),
            None
        );
    }

    #[test]
    fn string_functions_match_php() {
        assert_eq!(
            native("trim", vec![text(" \t\x0bab\0\n")]),
            Some(text("ab"))
        );
        assert_eq!(
            native("ltrim", vec![text("//a/b/"), text("/")]),
            Some(text("a/b/"))
        );
        assert_eq!(
            native("rtrim", vec![text("//a/b/"), text("/")]),
            Some(text("//a/b"))
        );
        assert_eq!(native("trim", vec![text("abc"), text("a..c")]), None);
        assert_eq!(
            native(
                "implode",
                vec![text("|"), list(vec![text("a"), Int(2), Bool(true), Null])]
            ),
            Some(text("a|2|1|"))
        );
        assert_eq!(
            native("implode", vec![text("|"), list(vec![Float(1.5)])]),
            None
        );
        assert_eq!(
            native("str_replace", vec![text("aa"), text("b"), text("aaaaa")]),
            Some(text("bba"))
        );
        assert_eq!(
            native("str_replace", vec![text(""), text("b"), text("a")]),
            None
        );
        assert_eq!(native("cast_string", vec![Int(-5)]), Some(text("-5")));
        assert_eq!(native("cast_string", vec![Bool(false)]), Some(text("")));
        assert_eq!(native("cast_string", vec![Float(1.0)]), None);
    }

    #[test]
    fn parameter_types_that_rust_checks_alone() {
        use super::runtime::{class_constant, typed_parameter, typed_value};
        assert_eq!(
            typed_parameter("(static fn(?string $v) => $v)(null)"),
            Some(("?string", "null"))
        );
        assert_eq!(
            typed_parameter("(static fn(User $v) => $v)($author)"),
            Some(("User", "$author"))
        );
        assert_eq!(
            typed_parameter("responseOk((static fn(TestResponse $v) => $v)($r))"),
            None
        );
        assert_eq!(typed_value("?array", &Null), Some(Null));
        assert_eq!(typed_value("string|null", &Null), Some(Null));
        assert_eq!(typed_value("mixed", &Null), Some(Null));
        assert_eq!(typed_value("string", &Null), None);
        assert_eq!(typed_value("?string", &text("a")), Some(text("a")));
        assert_eq!(typed_value("int|string", &text("5")), Some(text("5")));
        assert_eq!(typed_value("float", &Int(2)), Some(Float(2.0)));
        assert_eq!(typed_value("float", &Int(1 << 60)), None);
        assert_eq!(typed_value("int|float", &Int(2)), Some(Int(2)));
        // Coercions and class checks stay with PHP.
        assert_eq!(typed_value("string", &Int(2)), None);
        assert_eq!(typed_value("int", &text("2")), None);
        assert_eq!(typed_value("bool", &Int(1)), None);
        assert_eq!(typed_value("false", &Bool(false)), Some(Bool(false)));
        assert_eq!(typed_value("false", &Bool(true)), None);
        assert_eq!(typed_value("iterable", &list(vec![])), Some(list(vec![])));
        assert_eq!(typed_value("object", &Object(3)), Some(Object(3)));
        assert_eq!(typed_value("User", &Object(3)), None);
        assert_eq!(typed_value("Folder&MockInterface", &Object(3)), None);
        assert_eq!(typed_value("mixed", &Callback(0)), None);
        assert!(class_constant("ReceiptStatusEnum::COLLECTED"));
        assert!(class_constant("\\App\\Enums\\Role::Admin"));
        assert!(!class_constant("Role::class"));
        assert!(!class_constant("static::NAME"));
        assert!(!class_constant("Role::$name"));
        assert!(!class_constant("Role::from('a')"));
        assert!(!class_constant("Role::A->value"));
        assert!(Array(vec![(Int(0), Object(1))]).has_handles());
        assert!(!list(vec![text("a")]).has_handles());
    }

    #[test]
    fn array_functions_match_php() {
        let keyed = Array(vec![(text("a"), Int(1)), (Int(5), Int(2))]);
        assert_eq!(
            native("key_exists", vec![Int(5), keyed.clone()]),
            Some(Bool(true))
        );
        assert_eq!(native("key_exists", vec![text("5"), keyed.clone()]), None);
        assert_eq!(
            native(
                "unique",
                vec![list(vec![Int(1), text("1"), text("b"), Int(1)])]
            ),
            Some(Array(vec![(Int(0), Int(1)), (Int(2), text("b"))]))
        );
        assert_eq!(
            native("pop_pair", vec![keyed.clone()]),
            Some(list(vec![Int(2), Array(vec![(text("a"), Int(1))])]))
        );
        assert_eq!(
            native(
                "shift_pair",
                vec![Array(vec![
                    (Int(3), Int(1)),
                    (text("k"), Int(2)),
                    (Int(9), Int(3))
                ])]
            ),
            Some(list(vec![
                Int(1),
                Array(vec![(text("k"), Int(2)), (Int(0), Int(3))])
            ]))
        );
        assert_eq!(
            native("pop_pair", vec![list(vec![])]),
            Some(list(vec![Null, list(vec![])]))
        );
        assert_eq!(
            native("push_pair", vec![list(vec![Int(1)]), Int(2)]),
            Some(list(vec![Int(2), list(vec![Int(1), Int(2)])]))
        );
        assert_eq!(native("push_pair", vec![keyed.clone(), Int(2)]), None);
        // [...$a, $b, ...$c]: integer keys continue, string keys keep their first place and take the last value.
        assert_eq!(
            native(
                "spread:svs",
                vec![
                    Array(vec![(text("x"), Int(1)), (Int(7), Int(2))]),
                    Int(3),
                    Array(vec![(text("x"), Int(4)), (Int(0), Int(5))])
                ]
            ),
            Some(Array(vec![
                (text("x"), Int(4)),
                (Int(0), Int(2)),
                (Int(1), Int(3)),
                (Int(2), Int(5))
            ]))
        );
        assert_eq!(native("spread:s", vec![Object(1)]), None);
        assert_eq!(
            native("append", vec![list(vec![Int(1)]), Int(2)]),
            Some(list(vec![Int(1), Int(2)]))
        );
        assert_eq!(native("append", vec![keyed.clone(), Int(2)]), None);
        assert_eq!(
            native(
                "append_nested",
                vec![
                    Array(vec![(text("a"), list(vec![Int(1)]))]),
                    text("a"),
                    Int(2)
                ]
            ),
            Some(Array(vec![(text("a"), list(vec![Int(1), Int(2)]))]))
        );
        assert_eq!(
            native("append_nested", vec![list(vec![]), text("b"), Int(2)]),
            Some(Array(vec![(text("b"), list(vec![Int(2)]))]))
        );
    }
}
