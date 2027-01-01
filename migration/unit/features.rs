// The `array` store of laravel/pennant, which keeps its values in the process: one for the case and its application.
// The application in Rust keeps the values of its flags in the store `memory`, and in a case that is this one, so each
// reads what the other activated. Compiled inside backend.rs.

use std::sync::{Arc, Mutex};

use laravel::feature::{AnyFlag, FeatureStore, ScopeKey};

use super::packages;

const GUEST: &str = "__laravel_null";
const GLOBAL: &str = "__laravel_global";

/// Who a feature is for: `User|42`, by every name that the class of the model may have in either application.
#[derive(Clone, Debug, PartialEq)]
struct Scope {
    kinds: Vec<String>,
    id: String,
}

impl Scope {
    fn of(value: &Value) -> Result<Self> {
        let Some(found) = model(value) else { return Ok(Self { kinds: Vec::new(), id: packages::scope_name(value)? }) };
        Ok(Self { kinds: kinds(&found.class), id: string(&key(value)?)? })
    }

    fn told(key: &str) -> Self {
        match key.split_once('|') {
            Some((kind, id)) => Self { kinds: vec![kind.to_owned()], id: id.to_owned() },
            // A flag that is for nobody in particular is one that PHP asks without who is signed in.
            None => Self { kinds: Vec::new(), id: if key == GLOBAL { GUEST } else { key }.to_owned() },
        }
    }

    fn is(&self, other: &Self) -> bool {
        self.id == other.id && (self.kinds == other.kinds || self.kinds.iter().any(|kind| other.kinds.contains(kind)))
    }

    fn shown(&self) -> String {
        match self.kinds.first() {
            Some(kind) => format!("{kind}|{}", self.id),
            None if self.id == GUEST => "nobody".to_owned(),
            None => self.id.clone(),
        }
    }
}

fn kinds(class: &str) -> Vec<String> {
    let morph = crate::app_facts::MORPH_CLASSES.iter().filter(|(known, _)| *known == class).map(|(_, name)| (*name).to_owned());
    [short(class).to_owned(), class.to_owned()].into_iter().chain(morph).collect()
}

/// The classes of the models that a kind of scope may be.
fn models_of(kind: &str) -> Vec<&'static str> {
    crate::factories::MODELS.iter().map(|info| info.class).filter(|class| kinds(class).iter().any(|known| known == kind)).collect()
}

#[derive(Clone)]
struct Entry {
    /// As the application in Rust names it, or as PHP does when the other one has none of that name.
    name: String,
    scope: Scope,
    json: String,
    /// What the test gave it, which the application has to take.
    given: bool,
    /// A job ran since then. Pennant forgets its values after each job of a queue, and a job that runs at once is none.
    unsure: bool,
}

#[derive(Default)]
struct Kept {
    entries: Vec<Entry>,
    /// The features that the test answers, by the name in Rust: those that it defines, and those whose class it bound.
    asked: Vec<String>,
    /// The name in PHP of each feature that has another one in Rust.
    names: Vec<(String, String)>,
    /// Whether the application wrote here what it was asked to, to tell that this is its store.
    probed: Option<bool>,
    home: Option<asks::Home>,
}

type Shared = Arc<Mutex<Kept>>;

thread_local! {
    static KEPT: RefCell<Shared> = RefCell::default();
}

/// The stores of the cases that hear the jobs of their application, by the configuration of this one.
static HEARD: Mutex<Vec<(usize, std::sync::Weak<Mutex<Kept>>)>> = Mutex::new(Vec::new());

fn kept<T>(work: impl FnOnce(&mut Kept) -> T) -> T {
    KEPT.with_borrow(|shared| work(&mut locked(shared)))
}

/// The application of a case has its store, which goes on in the next application of that case.
pub fn register(app: &mut laravel::container::Registrar) {
    if !packages::in_memory() {
        return;
    }
    if !settings::goes_on() {
        KEPT.set(Shared::default());
    }
    let shared = KEPT.with_borrow(Shared::clone);
    app.features().extend("memory", move |_app| std::future::ready(Ok(Store(shared.clone()))));
}

pub fn begin() {
    kept(|kept| kept.home = Some(asks::Home::here()));
}

// --- The names ---------------------------------------------------------------------------------

/// `App\Features\NewDashboard`, `new-dashboard` and `new_dashboard` are one feature.
fn plain(name: &str) -> String {
    short(name).chars().filter(char::is_ascii_alphanumeric).map(|letter| letter.to_ascii_lowercase()).collect()
}

/// The flag of the application for a feature of PHP.
fn flag_of(feature: &str) -> Option<AnyFlag> {
    laravel::feature::find(feature).or_else(|| {
        let mut flags = laravel::feature::defined().filter(|flag| plain(flag.name()) == plain(feature));
        flags.next().filter(|_| flags.next().is_none())
    })
}

fn named(feature: &str) -> Result<String> {
    let Some(flag) = flag_of(feature) else { return Ok(feature.to_owned()) };
    let name = flag.name().to_owned();
    kept(|kept| match kept.names.iter().find(|(known, _)| *known == name) {
        Some((_, other)) if other != feature => Err(format!("needs PHP (the features {} and {}, which are one flag in the application in Rust)", short(other), short(feature)).into()),
        Some(_) => Ok(name),
        None => {
            kept.names.push((name.clone(), feature.to_owned()));
            Ok(name)
        }
    })
}

// --- What the test does ------------------------------------------------------------------------

/// The value that a feature has, and not the one that it would get.
pub fn stored(feature: &str, scope: &Value) -> Result<Option<Value>> {
    let (name, scope) = (named(feature)?, Scope::of(scope)?);
    let Some(entry) = kept(|kept| kept.find(&name, &scope).cloned()) else { return Ok(None) };
    if kept(|kept| kept.is_untold(&entry)) {
        return Err(untold(feature).into());
    }
    Ok(Some(parse_json(entry.json.as_bytes()).ok_or("a feature whose value is no JSON")?))
}

fn untold(feature: &str) -> String {
    format!("needs PHP (the feature {} after a job: Pennant forgets its values after each job of a queue, and the application in Rust doesn't tell one from a job that runs at once)", short(feature))
}

/// Keeps what the test gives, or what its own definition answers, which the application has to take as well.
pub fn put(feature: &str, scope: &Value, value: &Value) -> Result<()> {
    let name = named(feature)?;
    let scope_value = scope;
    let scope = Scope::of(scope)?;
    let json = json_text(value)?;
    if flag_of(feature).is_none() {
        if let Some(helper) = helper("Feature::set") {
            helper(vec![text(feature), scope_value.clone(), value.clone()])?;
        }
    }
    kept(|kept| {
        kept.entries.retain(|entry| !(entry.name == name && entry.scope.is(&scope)));
        kept.entries.push(Entry { name, scope, json, given: true, unsure: false });
    });
    listen()?;
    Ok(())
}

fn refuse_what_a_helper_has(entries: &[&Entry]) -> Result<()> {
    match entries.iter().find(|entry| entry.given && flag_of(&entry.name).is_none()).filter(|_| helper("Feature::set").is_some()) {
        Some(entry) => Err(format!("needs PHP (the feature {}, which the helper Feature::set gave and nothing takes back)", short(&entry.name)).into()),
        None => Ok(()),
    }
}

fn forget_those(is: impl Fn(&Entry) -> bool) -> Result<()> {
    kept(|kept| {
        refuse_what_a_helper_has(&kept.entries.iter().filter(|entry| is(entry)).collect::<Vec<_>>())?;
        kept.entries.retain(|entry| !is(entry));
        Ok(())
    })
}

pub fn forget(feature: &str, scope: &Value) -> Result<()> {
    let (name, scope) = (named(feature)?, Scope::of(scope)?);
    forget_those(|entry| entry.name == name && entry.scope.is(&scope))
}

/// `Feature::purge()`, and `Feature::flushCache()`: this store is no more than its cache.
pub fn purge(features: Option<&[String]>) -> Result<()> {
    let names = features.map(|features| features.iter().map(|feature| named(feature)).collect::<Result<Vec<_>>>()).transpose()?;
    forget_those(|entry| names.as_ref().is_none_or(|names| names.contains(&entry.name)))
}

pub fn for_everyone(features: &[String], value: &Value) -> Result<()> {
    let json = json_text(value)?;
    for feature in features {
        let name = named(feature)?;
        kept(|kept| {
            if let Some(entry) = kept.entries.iter().find(|entry| entry.name == name && entry.unsure) {
                return Err(untold(&entry.name));
            }
            kept.entries.iter_mut().filter(|entry| entry.name == name).for_each(|entry| (entry.json, entry.given) = (json.clone(), true));
            Ok(())
        })?;
    }
    Ok(())
}

fn lacks_flag(feature: &str, helper: &str) -> String {
    format!("needs PHP (the feature {}: the application in Rust has no flag of that name, nor the helper {helper})", short(feature))
}

/// The flag takes the value as one of its own type, and the store only notes that it was asked to keep it.
fn takes(flag: &AnyFlag, json: &str) -> Result<()> {
    kept(|kept| kept.probed = Some(false));
    let everyone = laravel::feature::everyone();
    let written = match json {
        "false" => wait(everyone.deactivate(flag)),
        _ => wait(everyone.activate_with(flag, serde_json::from_str::<serde_json::Value>(json)?)),
    };
    if let Err(error) = written {
        return Err(format!("needs PHP (the flag {} of the application in Rust doesn't take the value {json}: {error:#})", flag.name()).into());
    }
    if kept(|kept| kept.probed) != Some(true) {
        return Err("needs PHP (Feature::activate(): the application in Rust keeps its features in another store than `memory`, see FEATURE_STORE)".into());
    }
    Ok(())
}

/// Before the application runs: it has to take what the test gave its features, and read it here.
pub fn entered() -> Result<()> {
    if !packages::in_memory() {
        return Ok(());
    }
    let asked = packages::answered_by_test();
    if let Some(feature) = asked.iter().find(|feature| flag_of(feature).is_none()) {
        return Err(lacks_flag(feature, "Feature::define").into());
    }
    let asked = asked.iter().map(|feature| named(feature)).collect::<Result<Vec<_>>>()?;
    let given = kept(|kept| {
        kept.asked = asked;
        kept.entries.iter().filter(|entry| entry.given).cloned().collect::<Vec<_>>()
    });
    if given.is_empty() {
        return Ok(());
    }
    for entry in &given {
        let Some(flag) = flag_of(&entry.name) else {
            if helper("Feature::set").is_some() {
                continue;
            }
            return Err(lacks_flag(&entry.name, "Feature::set").into());
        };
        let is_read = kept(|kept| kept.probed) == Some(true);
        if !is_read || flag.is_rich() || !matches!(entry.json.as_str(), "true" | "false") {
            takes(&flag, &entry.json)?;
        }
    }
    listen()?;
    Ok(())
}

/// What the test answers for a scope that the application asked.
fn answer(name: &str, scope: &Scope) -> Result<String> {
    let feature = kept(|kept| kept.feature(name));
    let who = match scope.kinds.first() {
        None if scope.id == GUEST => Null,
        None => text(&scope.id),
        Some(kind) => {
            let actor = packages::steps_user();
            if actor != Null && Scope::of(&actor)?.is(scope) {
                actor
            } else if let [class] = models_of(kind).as_slice() {
                let id = scope.id.parse().map_or_else(|_| text(&scope.id), Int);
                static_call(class, "find", vec![id])?
            } else {
                Null
            }
        }
    };
    if who == Null && !scope.kinds.is_empty() {
        return Err(format!("needs PHP (what Feature::define() of {} answers for {})", short(&feature), scope.shown()).into());
    }
    let json = json_text(&packages::answer_of_test(&feature, &who)?.ok_or("a feature that the test answers")?)?;
    if let Some(flag) = flag_of(name).filter(|flag| flag.is_rich() || !matches!(json.as_str(), "true" | "false")) {
        takes(&flag, &json)?;
    }
    Ok(json)
}

// --- What the application does -----------------------------------------------------------------

impl Kept {
    fn find(&self, name: &str, scope: &Scope) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.name == name && entry.scope.is(scope))
    }

    fn a_job_ran(&mut self) {
        self.entries.iter_mut().filter(|entry| entry.given).for_each(|entry| entry.unsure = true);
    }

    /// The name that PHP has for a flag.
    fn feature(&self, name: &str) -> String {
        self.names.iter().find(|(known, _)| known == name).map_or(name, |(_, feature)| feature).to_owned()
    }

    /// Whether PHP may have forgotten the value, and would then answer another: with nothing that defines the feature, off.
    fn is_untold(&self, entry: &Entry) -> bool {
        let is_off = entry.json == "false" && !self.asked.contains(&entry.name) && packages::is_undefined(&self.feature(&entry.name));
        entry.unsure && !is_off
    }

    /// What is given to others than who the application asks for, when it can't be told that they are others.
    fn is_unlike(&self, name: &str, key: &str, scope: &Scope) -> bool {
        self.entries.iter().any(|entry| {
            let is_other_kind = scope.kinds.first().is_some_and(|kind| models_of(kind).is_empty()) && !entry.scope.kinds.is_empty() && entry.scope.id == scope.id;
            entry.name == name && entry.given && (is_other_kind || key == GLOBAL && entry.scope.id != GUEST)
        })
    }
}

/// The store of a case.
struct Store(Shared);

impl Store {
    fn read(&self, name: &str, key: &str) -> laravel::Result<Option<String>> {
        let scope = Scope::told(key);
        let (found, asked, home, trouble) = {
            let kept = locked(&self.0);
            let found = kept.find(name, &scope).cloned();
            let feature = kept.feature(name);
            let trouble = match &found {
                Some(entry) => kept.is_untold(entry).then(|| untold(&feature)),
                None => kept.is_unlike(name, key, &scope).then(|| format!("needs PHP (the feature {} for {key}: the test gave it to others that the application in Rust names in another way)", short(&feature))),
            };
            (found, kept.asked.iter().any(|asked| asked == name), kept.home.clone(), trouble)
        };
        let fail = |why: String| {
            if let Some(home) = &home {
                home.fail(&why);
            }
            laravel::Error::msg(why)
        };
        if let Some(why) = trouble {
            return Err(fail(why));
        }
        match (found, &home) {
            (Some(entry), _) => Ok(Some(entry.json)),
            (None, Some(home)) if asked => {
                let (feature_name, name) = (name, name.to_owned());
                let json = home.run("Feature::define()", move || answer(&name, &scope).map_err(|error| error.to_string())).map_err(fail)?;
                // PHP keeps it from then on.
                Ok(Some(self.write(feature_name, key, &json, false).unwrap_or(json)))
            }
            _ => Ok(None),
        }
    }

    fn write(&self, name: &str, key: &str, value: &str, replaces: bool) -> Option<String> {
        let scope = Scope::told(key);
        let mut kept = locked(&self.0);
        if let Some(entry) = kept.entries.iter_mut().find(|entry| entry.name == name && entry.scope.is(&scope)) {
            if !replaces {
                return Some(entry.json.clone());
            }
            (entry.json, entry.unsure) = (value.to_owned(), false);
            return None;
        }
        kept.entries.push(Entry { name: name.to_owned(), scope, json: value.to_owned(), given: false, unsure: false });
        None
    }
}

impl FeatureStore for Store {
    async fn get_many(&self, features: &[&str], scopes: &[ScopeKey]) -> laravel::Result<laravel::feature::StoredValues> {
        let mut found = std::collections::HashMap::new();
        for (feature, scope) in features.iter().flat_map(|feature| scopes.iter().map(move |scope| (feature, scope))) {
            if let Some(value) = self.read(feature, scope.as_str())? {
                found.insert(((*feature).to_owned(), scope.clone()), value);
            }
        }
        Ok(found)
    }

    async fn add(&self, feature: &str, scope: &ScopeKey, value: &str) -> laravel::Result<Option<String>> {
        Ok(self.write(feature, scope.as_str(), value, false))
    }

    async fn set(&self, feature: &str, scope: &ScopeKey, value: &str) -> laravel::Result<()> {
        self.write(feature, scope.as_str(), value, true);
        Ok(())
    }

    async fn update_all(&self, feature: &str, value: &str) -> laravel::Result<()> {
        let mut kept = locked(&self.0);
        if kept.probed == Some(false) {
            kept.probed = Some(true);
            return Ok(());
        }
        kept.entries.iter_mut().filter(|entry| entry.name == feature).for_each(|entry| value.clone_into(&mut entry.json));
        Ok(())
    }

    async fn forget(&self, feature: &str, scope: &ScopeKey) -> laravel::Result<()> {
        let scope = Scope::told(scope.as_str());
        locked(&self.0).entries.retain(|entry| !(entry.name == feature && entry.scope.is(&scope)));
        Ok(())
    }

    async fn purge(&self, features: &[&str]) -> laravel::Result<()> {
        locked(&self.0).entries.retain(|entry| !features.contains(&entry.name.as_str()));
        Ok(())
    }

    async fn stored_names(&self) -> laravel::Result<Vec<String>> {
        let mut names: Vec<String> = locked(&self.0).entries.iter().map(|entry| entry.name.clone()).collect();
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }
}

// --- The jobs -----------------------------------------------------------------------------------

/// The application that the case is in now tells this store of its jobs.
fn listen() -> Result<()> {
    let Some(application) = here(crate::browser_data::hears_jobs)? else { return Ok(()) };
    let store = KEPT.with_borrow(|shared| Arc::downgrade(shared));
    let mut heard = locked(&HEARD);
    heard.retain(|(known, store)| *known != application && store.strong_count() > 0);
    heard.push((application, store));
    Ok(())
}

/// A job ran in the application with this configuration.
pub fn job_ran(application: usize) {
    let store = locked(&HEARD).iter().find(|(known, _)| *known == application).and_then(|(_, store)| store.upgrade());
    if let Some(store) = store {
        locked(&store).a_job_ran();
    }
}
