// The seeders of the application: they are data that a test asks for, as its factories, so their own PHP runs here.
// What they ask of the application's services still needs PHP. Compiled inside backend.rs, as models.rs.

pub const SEEDER: &str = "Illuminate\\Database\\Seeder";
/// The trait whose run() has no events, which factories.rs writes as an interface.
pub const WITHOUT_EVENTS: &str = "Illuminate\\Database\\Console\\Seeds\\WithoutModelEvents";
/// What `$this->command` is when `db:seed` runs the seeder: its output is nobody's.
const COMMAND: &str = "Illuminate\\Database\\Console\\Seeds\\SeedCommand";

/// What `$this->container` is when Laravel makes the seeder, as `app()` gives it.
const CONTAINER: &str = "Illuminate\\Foundation\\Application";

/// Whether the evaluator has what a parent of a class of these gives.
pub fn is_framework(parent: &str) -> bool {
    parent.trim_start_matches('\\') == SEEDER
}

/// The PHP of a seeder, read when a test asks for it: all of them are too much for the program.
pub fn source(class: &str) -> Result<Option<String>> {
    let Some((_, path)) = crate::factories::SEEDERS.iter().find(|(known, _)| *known == class) else { return Ok(None) };
    std::fs::read_to_string(path).map(Some).map_err(|error| format!("the seeder {class}: {path}: {error}").into())
}

pub fn is_seeder(class: &str) -> bool {
    let class = class.trim_start_matches('\\');
    crate::factories::SEEDERS.iter().any(|(known, _)| *known == class)
}

/// `require database_path('operations/2026_....php')`: what the file of an operation on the data returns.
pub fn operation(path: &str) -> Result<Value> {
    let name = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".php");
    let class = format!("Operations\\_{}", name.replace(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_', "_"));
    language::new_of_test(&class, &[])?.ok_or_else(|| format!("needs PHP (the operation {name})").into())
}

/// The seeder that the container makes. A service that its constructor asks for has no code here: a seeder that calls
/// it needs PHP then, and one that doesn't runs.
pub fn make(class: &str) -> Result<Value> {
    language::injected(class, &[])?.ok_or_else(|| format!("needs PHP (the seeder {})", short(class)).into())
}

/// `$this->seed(Seeder::class)`, as `db:seed --class` does.
pub fn seed(args: &[Value]) -> Result<Value> {
    let classes = match args {
        [] => list!["Database\\Seeders\\DatabaseSeeder"],
        [Array(classes)] => Array(classes.clone()),
        [class] => list![class.clone()],
        _ => return Err("$this->seed() with these arguments".into()),
    };
    let work = || {
        for (_, class) in array_items(classes) {
            run(&string(&class)?, &object(COMMAND, Vec::new()), &object(CONTAINER, Vec::new()), &[])?;
        }
        Ok(Null)
    };
    #[cfg(rust_data)]
    return super::data::unguarded(work);
    #[cfg(not(rust_data))]
    work()
}

fn run(class: &str, command: &Value, container: &Value, parameters: &[(Value, Value)]) -> Result<Value> {
    let seeder = make(class)?;
    set_property(&seeder, "command", command.clone());
    if *container != Null {
        set_property(&seeder, "container", container.clone());
    }
    invoked(&seeder, class, parameters)
}

/// `$seeder->__invoke([...])`: run(). With a container its parameters are those given by name or by class and what the
/// container makes; without one PHP calls it with them as they are.
fn invoked(seeder: &Value, class: &str, parameters: &[(Value, Value)]) -> Result<Value> {
    let Some(function) = language::parameters(class, "run") else {
        return Err(format!("Method [run] missing from {class}").into());
    };
    let has_container = super::answers::property_of(seeder, "container") != Null;
    let given = |index: usize, name: &str| {
        let is_of = |known: &Value| match known {
            Int(at) => !has_container && *at == index as i64,
            known if *known == text(name) => true,
            known => has_container && *known == text(function.params[index].kind.trim_start_matches('\\')),
        };
        parameters.iter().find(|(known, _)| is_of(known)).map(|(_, value)| value.clone())
    };
    let args = language::container_args(&function.params, &given, &format!("{}::run()", short(class)))?;
    let work = || language::method(seeder, "run", &args)?.ok_or_else(|| "a seeder without run()".into());
    #[cfg(rust_data)]
    if language::is_kind(class, WITHOUT_EVENTS) {
        return super::data::quietly(work);
    }
    work()
}

/// What a seeder has from Laravel's class.
pub fn method(target: &Value, class: &str, name: &str, args: &[Value]) -> Result<Option<Value>> {
    if class == COMMAND {
        return Ok(match name {
            "info" | "line" | "warn" | "error" | "comment" | "question" | "alert" | "newLine" | "table" => Some(Null),
            _ => None,
        });
    }
    if !language::is_kind(class, SEEDER) {
        return Ok(None);
    }
    let (classes, parameters) = match (name, args) {
        ("__invoke", []) => return invoked(target, class, &[]).map(Some),
        ("__invoke", [Array(parameters)]) => return invoked(target, class, parameters).map(Some),
        ("setCommand" | "setContainer", [value]) => {
            set_property(target, &name[3..].to_ascii_lowercase(), value.clone());
            return Ok(Some(target.clone()));
        }
        ("call" | "callSilent", [classes, rest @ ..]) => (classes, rest.get(usize::from(name == "call")).cloned()),
        ("callWith", [classes, parameters]) => (classes, Some(parameters.clone())),
        _ => return Ok(None),
    };
    let classes = if let Array(_) = classes { classes.clone() } else { list![classes.clone()] };
    let parameters = array_items(parameters.unwrap_or(Null));
    let (command, container) = (super::answers::property_of(target, "command"), super::answers::property_of(target, "container"));
    for (_, class) in array_items(classes) {
        run(&string(&class)?, &command, &container, &parameters)?;
    }
    Ok(Some(target.clone()))
}
