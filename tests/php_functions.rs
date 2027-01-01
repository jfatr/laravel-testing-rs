//! The PHP that `cargo laravel-test suite rust` evaluates in Rust (migration/unit/backend.rs) gives
//! what PHP gives. Each expression runs with random small values in both; the evaluator may answer
//! "needs PHP", but never another value. It needs `php` on PATH.
//!
//! `PHP_FUNCTIONS_CASES` is the number of cases of each expression, and `PHP_FUNCTIONS_SEED` the
//! seed: a longer search is `PHP_FUNCTIONS_CASES=100000 cargo test --test php_functions`.
#![allow(dead_code, unused, clippy::all)]

include!("../migration/unit/runtime.rs");
include!("../migration/unit/testing.rs");
include!("../migration/unit/backend.rs");

// What `suite rust` writes for an application (src/suite/rust.rs, migration/runner/factories.php).
mod helpers {
    use super::{rust_backend::Helper, *};

    pub fn helpers() -> Vec<(&'static str, Helper)> {
        vec![
            // Each one gives back what it got, the object among it.
            ("Scoring->score", |args| {
                let (_, kept) = rust_backend::plain_object(&args[0]).ok_or("no object")?;
                // What a class of the tests that extends it writes instead.
                if rust_backend::language::overrides(&args[0], "rates")? {
                    let rates = rust_backend::php("$value0->rates()", vec![args[0].clone()])?;
                    return Ok(list![kept[0].1.clone(), args[1].clone(), rates]);
                }
                Ok(list![kept[0].1.clone(), args[1].clone()])
            }),
            ("Scoring::extended", |_| Ok(Null)),
            ("Scales->weigh", |args| Ok(args[1].clone())),
            // `split(&$rate, &$rest)`
            ("Rates->split", |args| {
                let rate = rust_backend::int_of(&args[1])?;
                rust_backend::write_argument(0, Int(rate / 2));
                rust_backend::write_argument(1, Int(rate % 2));
                Ok(Null)
            }),
            ("Rates->twice", |args| {
                rust_backend::int_of(&args[1]).map(|rate| Value::Int(rate * 2))
            }),
            // A cast: the value, the column, what the row has so far and its own parameters.
            ("Coins::set", |args| {
                let args = args
                    .into_iter()
                    .zip(0..)
                    .map(|(arg, at)| (Value::Int(at), arg));
                Ok(Value::Array(args.collect()))
            }),
            ("Coins::get", |args| Ok(args[0].clone())),
            // A method of an enum: the case first, as its value.
            ("Status->after", |args| {
                Ok(list![args[0].clone(), args[1].clone()])
            }),
            // A class that the application has in Rust: made by its constructor, or with methods only.
            ("Parcel::__construct", |args| {
                Ok(rust_backend::object(
                    "App\\Services\\Parcel",
                    vec![("weight".into(), args[0].clone())],
                ))
            }),
            // The one of the container has what the application gives it.
            ("Parcel::resolve", |_| {
                Ok(rust_backend::object(
                    "App\\Services\\Parcel",
                    vec![("weight".into(), Int(5))],
                ))
            }),
            // An Iterator, which gives the parcels of a belt that a loop may add to.
            ("Belt->valid", |args| {
                let (_, belt) = rust_backend::plain_object(&args[0]).ok_or("no object")?;
                Ok(Value::Bool(belt[0].1 != Int(0)))
            }),
            ("Belt->current", |args| {
                let (_, belt) = rust_backend::plain_object(&args[0]).ok_or("no object")?;
                Ok(belt[0].1.clone())
            }),
            ("Belt->next", |args| {
                let (_, belt) = rust_backend::plain_object(&args[0]).ok_or("no object")?;
                let left = rust_backend::int_of(&belt[0].1)? - 1;
                rust_backend::set_property(&args[0], "left", Int(left));
                Ok(Null)
            }),
            // Where the application in Rust gets the object that a test puts in the container.
            ("Parcel::instance", |args| {
                rust_backend::php("$parcel->weight * 2\0parcel", vec![args[0].clone()])?;
                Err("the parcel reached the application".into())
            }),
            // What the application would need for this one, unless it weighs what every ferry does.
            ("Ferry::lacks", |args| {
                rust_backend::php(
                    "$ferry->weight === 1 ? null : 'a place for a Ferry of ' . $ferry->weight\0ferry",
                    vec![args[0].clone()],
                )
            }),
            // What a data class does with what it has, which only the project can say.
            ("Limits->twice", |args| {
                rust_backend::php("$times * 2\0times", vec![args[1].clone()])
            }),
            ("Scale->reads", |args| {
                rust_backend::php("$parcel->weight * 2\0parcel", vec![args[1].clone()])
            }),
        ]
    }
}
mod factories {
    use super::rust_backend::ModelInfo;
    const MODEL: ModelInfo = ModelInfo {
        class: "",
        table: "",
        key: "id",
        route_key: None,
        key_type: "int",
        replicated_without: &[("id", false), ("laravel_through_key", false)],
        created_at: None,
        updated_at: None,
        deleted_at: None,
        defaults: &[],
        relations: &[],
        children: &[],
        parents: &[],
        ancestors: &[],
        events: &[],
        scopes: &[],
        php_casts: &[],
        factory: None,
        states: &[],
    };
    pub static MODELS: &[ModelInfo] = &[
        ModelInfo {
            class: "App\\Models\\Author",
            table: "authors",
            children: &[("posts", "App\\Models\\Post", "author_id", "id")],
            ..MODEL
        },
        ModelInfo {
            class: "App\\Models\\Post",
            table: "posts",
            parents: &[("author", "App\\Models\\Author", "author_id", "id")],
            ancestors: &[
                "Illuminate\\Database\\Eloquent\\Model",
                "App\\Contracts\\Told",
            ],
            php_casts: &[
                (
                    "options",
                    "Illuminate\\Database\\Eloquent\\Casts\\AsArrayObject",
                ),
                (
                    "labels",
                    "Illuminate\\Database\\Eloquent\\Casts\\AsCollection",
                ),
            ],
            ..MODEL
        },
        ModelInfo {
            class: "App\\Models\\Ticket",
            table: "tickets",
            events: &[
                ("saving", "app/Models/Ticket.php:10"),
                ("saving", "app/Models/Ticket.php:20"),
                ("updating", "App\\Observers\\TicketObserver@updating"),
                ("updated", "App\\Observers\\TicketObserver@updated"),
                ("updated", "App\\Observers\\LateObserver@updated"),
                ("deleted", "App\\Observers\\TicketObserver@deleted"),
            ],
            php_casts: &[("price", "App\\Casts\\Coins:cents,eur")],
            ..MODEL
        },
        // It keeps its dates by itself, and makes its code.
        ModelInfo {
            class: "App\\Models\\Voucher",
            table: "vouchers",
            replicated_without: &[("id", false), ("created_at", false), ("code", true)],
            ..MODEL
        },
    ];
    use super::rust_backend::laravel_data::DataClass;
    pub static DATA_CLASSES: &[DataClass] = &[
        DataClass {
            name: "App\\Data\\Limits",
            properties: &[
                ("rate", &["float"], true, false, None, ["", "", ""]),
                ("name", &["string"], true, true, None, ["", "", ""]),
                (
                    "status",
                    &["App\\Enums\\Status"],
                    false,
                    false,
                    Some("\"open\""),
                    ["", "", ""],
                ),
                ("most", &["int"], false, true, None, ["", "", ""]),
                (
                    "roomSize",
                    &["int"],
                    true,
                    true,
                    Some("optional"),
                    ["room_size", "size", ""],
                ),
                (
                    "places",
                    &["array"],
                    true,
                    false,
                    Some("optional"),
                    ["", "", "App\\Data\\Inner"],
                ),
                (
                    "tags",
                    &["array"],
                    true,
                    false,
                    Some("optional"),
                    ["", "", ""],
                ),
                (
                    "inner",
                    &["App\\Data\\Inner"],
                    true,
                    true,
                    Some("null"),
                    ["", "", ""],
                ),
            ],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Inner",
            array: "its own toArray()",
            constructor: "function ($__case) { if (is_string($__case->city)) { $__case->city = strtoupper($__case->city); } }",
            properties: &[("city", &["string"], false, false, None, ["", "", ""])],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Told",
            gap: "a fromArray() of its own",
            properties: &[(
                "wordsOf",
                &["string"],
                false,
                true,
                Some("null"),
                ["", "", ""],
            )],
            from_array: true,
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Graded",
            properties: &[
                (
                    "level",
                    &["App\\Enums\\Grade"],
                    false,
                    false,
                    None,
                    ["", "", ""],
                ),
                ("name", &["string"], false, true, None, ["", "", ""]),
            ],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Place",
            properties: &[(
                "limits",
                &["App\\Data\\Limits"],
                false,
                false,
                Some("new App\\Data\\Limits {\"status\":\"done\",\"most\":4,\"inner\":null}"),
                ["", "", ""],
            )],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Options",
            constructor: "function ($case, $rates, $state = null) { if (is_array($rates)) { $case->set($rates); } }",
            properties: &[
                (
                    "rates",
                    &["array"],
                    true,
                    false,
                    Some("optional"),
                    ["", "", ""],
                ),
                (
                    "state",
                    &["?App\\Enums\\Status"],
                    true,
                    true,
                    Some("optional"),
                    ["", "", ""],
                ),
            ],
            before: &[
                "function (array $properties) { return array_filter($properties, static fn (mixed $value): bool => $value !== null); }",
                "function (array $properties, $class) { \
                 $known = $class->properties->flatMap(fn ($property): array => [$property->name, $property->inputMappedName])->filter()->values()->all(); $unknown = array_filter(array_keys($properties), fn ($name) => !in_array($name, $known, true)); \
                 return $unknown === [] ? $properties : ['rates' => [$class->name]]; }",
            ],
            methods: &[(
                "set",
                "function ($case, array $rates) { foreach ($rates as $key => $rate) { $case->rates[$key] = \\App\\Data\\Inner::from($rate); } }",
            )],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Systems",
            properties: &[(
                "kinds",
                &["array", "!cast"],
                false,
                true,
                Some("null"),
                ["", "", ""],
            )],
            ..DataClass::NONE
        },
        DataClass {
            name: "App\\Data\\Strange",
            gap: "a pipeline() of its own",
            new: "a parameter that is no property",
            ..DataClass::NONE
        },
    ];
    pub static TOKEN_MODEL: &str = "";
    pub static APPLICATION: &[&str] = &["App\\"];
    pub static ENUMS: &[(&str, &str, &str)] = &[
        ("App\\Enums\\Status", "Open", "\"open\""),
        ("App\\Enums\\Status", "Done", "\"done\""),
        ("App\\Enums\\Door", "Open", "\"open\""),
        ("App\\Enums\\Grade", "Low", "1"),
        ("App\\Enums\\Grade", "High", "2"),
    ];
    pub static ANCESTORS: &[(&str, &[&str])] = &[];
    pub static ENUM_METHODS: &[(&str, &str, &[(&str, &str)])] = &[
        (
            "App\\Enums\\Status",
            "says",
            &[("\"open\"", "\"to do\""), ("\"done\"", "\"finished\"")],
        ),
        ("App\\Enums\\Door", "says", &[("\"open\"", "\"come in\"")]),
    ];
    pub static STATE_FUNCTIONS: &[(&str, &str, &str)] = &[];
    pub static TREES: &[(&str, &str, &str)] = &[];
    pub static FACTORY_STATICS: &[(&str, &str, &str)] = &[
        (
            "Database\\Factories\\AuthorFactory::$ids",
            "Database\\Factories\\AuthorFactory::$ids",
            "[]",
        ),
        // Two classes of one short name, and a child that shares the one of its parent.
        (
            "App\\Observers\\One\\Counter::$seen",
            "App\\Observers\\One\\Counter::$seen",
            "0",
        ),
        (
            "App\\Observers\\Two\\Counter::$seen",
            "App\\Observers\\Two\\Counter::$seen",
            "0",
        ),
        (
            "App\\Observers\\Two\\Counter::$all",
            "App\\Observers\\Base::$all",
            "5",
        ),
        (
            "App\\Observers\\Base::$all",
            "App\\Observers\\Base::$all",
            "5",
        ),
    ];
    pub static CONSTANTS: &[&str] = &[];
    pub static CASTS_OF_NULL: &[&str] = &[];
    pub static EAGER: &[(&str, &str)] = &[];
    pub static CAST_METHODS: &[(&str, &str, &str)] = &[];
    pub static OUTLINES: &[(&str, &str, &str, &[&str], &[&str])] = &[];
    pub static UNIT_ENUMS: &[&str] = &[];
    pub static STRICT_TYPES: Option<bool> = Some(false);
    pub static METHODS: &[(&str, &[&str])] = &[];
    pub static CASE_CONSTANTS: &[(&str, &str, &str, &str)] = &[];
    pub static SEEDERS: &[(&str, &str)] = &[];
    pub static PHP_CONSTANTS: &[(&str, &str)] = &[
        ("App\\Services\\Rates->table", "\"rates\""),
        ("TEST_SIZE", "[1,2]"),
        ("the version of Carbon", "3"),
    ];
    pub static PHP_SIGNATURES: &[(&str, &[(&str, &str)])] = &[
        (
            "json_encode",
            &[("value", ""), ("flags", "0"), ("depth", "512")],
        ),
        ("?::groupBy", &[("groupBy", ""), ("preserveKeys", "false")]),
    ];
    pub static EXCEPTIONS: &[(&str, &[&str], bool)] = &[];
    pub static COLLECTIONS: &[&str] = &[];
    pub static TEST_CLASSES: &[(&str, &str)] = &[
        (
            "Tests\\Support\\WideBasket",
            "extends \\Tests\\Support\\Basket { public string $end = '!'; \
         public function shown(): string { return \\Tests\\Support\\Basket::shown() . $this->end; } }",
        ),
        (
            "Tests\\Support\\Basket",
            "{ public const LIMIT = 2 + 1; public static int $made = 4; private array $items = []; \
         public function __construct(private readonly string $name = 'basket') {} \
         public function add(string $item, int $times = 1): static { for ($i = 0; $i < $times; $i++) { $this->items[] = $item; } return $this; } \
         public function shown(): string { return $this->name . ':' . implode(',', $this->items); } }",
        ),
        (
            "Tests\\RequestFactories\\Desk\\CloseRequestFactory",
            "extends \\Worksome\\RequestFactories\\RequestFactory { public function definition(): array { return ['reason' => 'done']; } }",
        ),
        (
            "Tests\\RequestFactories\\Desk\\Sealed",
            "extends \\Worksome\\RequestFactories\\RequestFactory { public function definition(): array { return ['label' => \\App\\Support\\Label::short('wax')]; } }",
        ),
        (
            "App\\Data\\Told",
            "extends \\Spatie\\LaravelData\\Data { public function __construct(public ?string $wordsOf = null) {} \
         public static function fromArray(array $kept): \\App\\Data\\Told { $now = []; foreach ($kept as $name => $value) { $now[\\Illuminate\\Support\\Str::camel($name)] = $value; } \
         return new \\App\\Data\\Told(wordsOf: \\App\\Data\\Told::told($now['wordsOf'] ?? null)); } \
         private static function told(mixed $value): ?string { return is_string($value) ? $value : null; } }",
        ),
        // Over a class of the application that the project has helpers for, with and without leave to extend it.
        (
            "Tests\\Support\\FixedScoring",
            "extends \\App\\Services\\Scoring { public $rates = [2]; public function rates(): array { return $this->rates; } }",
        ),
        (
            "Tests\\Support\\FixedStock",
            "extends \\App\\Services\\Stock { public function count(): int { return 1; } }",
        ),
        // `static`, `self` and `parent` come as the names of their classes (classBody() of factories.php).
        (
            "Database\\Seeders\\OwnerMaker",
            "{ protected ?string $document = null; protected string $kind = 'other'; private static int $made = 0; \
         protected function __construct(protected readonly string $name, protected \\Tests\\Support\\Basket $basket) {} \
         public function with(string $document): static { $this->document = $document; return $this; } \
         public function make(): string { \\Database\\Seeders\\OwnerMaker::$made++; return $this->kind() . ' ' . $this->described() . ' ' . \\Database\\Seeders\\OwnerMaker::$made; } \
         protected function described(): string { return $this->name . '/' . $this->document; } }",
        ),
        (
            "Database\\Seeders\\CompanyMaker",
            "extends \\Database\\Seeders\\OwnerMaker implements \\App\\Contracts\\Maker { protected string $kind = 'company'; \
         public static function of(string $name, string $basket = 'none'): self { return new \\Database\\Seeders\\CompanyMaker($name, new \\Tests\\Support\\Basket($basket)); } \
         protected function kind(): string { return $this->kind; } \
         protected function described(): string { return '<' . \\Database\\Seeders\\OwnerMaker::described() . '>'; } }",
        ),
        (
            "Tests\\Support\\Marker",
            "{ public function marked(string $text): string { return (new class($text) { public function __construct(private string $text) {} \
         public function read(): string { return '[' . $this->text . ']'; } })->read(); } }",
        ),
        // The container gives it what `make()` doesn't say.
        (
            "Database\\Seeders\\StockMaker",
            "{ public function __construct(private string $name, private \\Tests\\Support\\Basket $basket, private \\App\\Services\\Stock $stock, private int $size = 7) {} \
         public static function of(string $name): self { return app(\\Database\\Seeders\\StockMaker::class, ['name' => $name]); } \
         public function shown(): string { return $this->name . $this->basket->shown() . $this->size; } \
         public function count(): int { return $this->stock->count(); } }",
        ),
        (
            "Database\\Seeders\\AllSeeder",
            "extends \\Illuminate\\Database\\Seeder { public function run(): void { $this->call([\\Database\\Seeders\\OneSeeder::class]); $this->callWith(\\Database\\Seeders\\OneSeeder::class, ['by' => 5]); } }",
        ),
        (
            "Database\\Seeders\\OneSeeder",
            "extends \\Illuminate\\Database\\Seeder { public static int $ran = 0; public function run(int $by = 1): void { \\Database\\Seeders\\OneSeeder::$ran += $by; } }",
        ),
    ];
    pub static QUEUED_LISTENERS: &[&str] = &[];
    pub static BATCHED: &[(&str, bool)] = &[];
    pub static MAIL_MESSAGES: &[&str] = &[];
    pub static RETURNS: &[(&str, &str, &str)] = &[];
    pub static SERVICE_RETURNS: &[(&str, &str, &str)] = &[
        ("App\\Services\\Desk", "::stage", "App\\Enums\\Status"),
        ("App\\Services\\Desk", "::counts", "array"),
        ("App\\Services\\Desk", "::waiting", "collection"),
        ("App\\Services\\Desk", "opensAt", "date"),
    ];
    pub static SERVICE_PROPERTIES: &[(&str, &str, &str)] =
        &[("App\\Support\\Busy", "table", "\"desks\"")];
    pub static LISTENERS: &[(&str, &str, &str)] = &[
        (
            "App\\Models\\Ticket",
            "app/Models/Ticket.php:10",
            "function ($ticket) { $ticket->log .= 'first,'; if ($ticket->title === 'halt') { return true; } if ($ticket->title === 'stop') { return false; } }",
        ),
        (
            "App\\Models\\Ticket",
            "app/Models/Ticket.php:20",
            "function ($ticket) { $ticket->log .= 'second,'; }",
        ),
    ];
    pub static OBSERVERS: &[(&str, &[(&str, &str)], &str)] = &[
        ("App\\Observers\\LateObserver", &[], "commit"),
        ("App\\Observers\\TicketObserver", &[], ""),
    ];
    pub static OBSERVER_METHODS: &[(&str, &str, &str)] = &[
        (
            "App\\Observers\\LateObserver",
            "updated",
            "function ($__observer, $ticket) { $ticket->log .= 'late,'; }",
        ),
        (
            "App\\Observers\\TicketObserver",
            "updating",
            "function ($__observer, $ticket) { if ($ticket->isDirty('title') && $__observer->wants($ticket)) { $ticket->slug = strtolower($ticket->title); } }",
        ),
        (
            "App\\Observers\\TicketObserver",
            "wants",
            "function ($__observer, $ticket) { return !empty($ticket->title); }",
        ),
        (
            "App\\Observers\\TicketObserver",
            "updated",
            "function ($__observer, $ticket) { if ($ticket->wasChanged('title')) { $ticket->log .= $ticket->getOriginal('title') . '>' . $ticket->title . ','; } }",
        ),
        (
            "App\\Observers\\TicketObserver",
            "labels",
            "function ($__observer, $ticket) { $__observer->marker->mark($ticket); $ticket->slug = \\App\\Support\\Label::of($ticket); }",
        ),
        (
            "App\\Observers\\TicketObserver",
            "deleted",
            "function ($__observer, $ticket) { $ticket->log .= 'gone,'; \\App\\Support\\Shelf::clear($ticket); }",
        ),
    ];
    pub static REQUEST_FACTORIES: &[(&str, &str)] = &[(
        "App\\Http\\Requests\\Desk\\SealRequest",
        "Tests\\RequestFactories\\Desk\\Sealed",
    )];
    pub static LISTENER_SERVICES: &[(&str, &[(&str, &str)])] = &[];
    pub static LISTENER_BINDINGS: &[(&str, &str)] = &[];
    pub static LISTENER_METHODS: &[(&str, &str, &str)] = &[
        (
            "App\\Support\\Label",
            "::of",
            "function ($ticket) { return \\App\\Support\\Label::short($ticket->title) . '/'; }",
        ),
        (
            "App\\Support\\Label",
            "::short",
            "function ($title) { return substr($title, 0, 2); }",
        ),
        (
            "App\\Support\\Marker",
            "mark",
            "function ($__observer, $ticket) { $ticket->log .= 'marked,'; }",
        ),
    ];
    pub static MODEL_PROPERTIES: &[(&str, &str, &str)] = &[
        ("App\\Models\\Ticket", "loud", "false"),
        ("App\\Models\\Ticket", "marked", ""),
    ];
}
mod signatures {
    pub static SIGNATURES: &[(&str, &[(&str, &str)])] = &[];
}
mod php_env {
    pub static APP_KEY: Option<&str> = None;
    pub static APP_CIPHER: Option<&str> = None;
    pub static DEFINED: &[&str] = &["APP_LOCALE"];
}
pub static PHP_FUNCTIONS: &[&str] = &[
    "function room_10a0ea20(int $size) { return walls_10a0ea20() * $size; }",
    "function room_3ad5c0d1(int $size) { return walls_3ad5c0d1() * $size; }",
    "function walls_10a0ea20() { return 4; }",
    "function walls_3ad5c0d1() { return 4; }",
    "function hall_10a0ea20() { return 1; }",
    "function hall_3ad5c0d1() { return 2; }",
    "function countedByItself(string $name): string { static $calls = 0; $calls++; return $name.$calls; }",
];

/// Values of one kind, small so that a difference reads at a glance and the odd ones come up.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }

    fn join(&mut self, parts: &[&str], most: usize) -> Value {
        let count = self.below(most + 1);
        text(&(0..count).map(|_| self.pick(parts)).collect::<String>())
    }

    fn scalar(&mut self) -> Value {
        match self.below(8) {
            0 => Null,
            1 => Bool(self.below(2) == 1),
            2 => Int(self.pick(&[0, 1, -1, 2, 10, 1234567, i64::MAX])),
            3 => Float(self.pick(&[
                0.0,
                -0.0,
                1.0,
                0.5,
                -1.5,
                0.1,
                0.1 + 0.2,
                1234567.891,
                1e15,
                1e17,
                1e20,
                -1e19,
                1e-5,
                1e300,
            ])),
            4 | 5 => self.value('n'),
            _ => self.value('s'),
        }
    }

    fn array(&mut self, item: fn(&mut Self) -> Value) -> Value {
        let named = self.below(3);
        Array(
            (0..self.below(4))
                .map(|index| {
                    let key = match named {
                        0 => text(["a", "b", "c"][index]),
                        1 if index == 0 => text("a"),
                        1 => Int(index as i64 + 4),
                        _ => Int(index as i64),
                    };
                    (key, item(self))
                })
                .collect(),
        )
    }

    fn value(&mut self, kind: char) -> Value {
        const TEXT: &[&str] = &[
            "a",
            "B",
            "1",
            "0",
            " ",
            "-",
            ".",
            "é",
            "Ñ",
            "/",
            "\n",
            "\"",
            "_",
            "e",
            "\u{1f600}",
        ];
        match kind {
            // Text; bytes that may not be UTF-8; numeric strings; numbers; anything; arrays of anything.
            's' => self.join(TEXT, 4),
            'b' => match self.value('s') {
                Text(mut bytes) => {
                    if self.below(4) == 0 {
                        bytes.push(self.pick(&[0, 0xff, 0xc3, 0x7f, 0x0c, 0x0b]));
                    }
                    Text(bytes)
                }
                other => other,
            },
            'n' => self.join(
                &[
                    "1",
                    "0",
                    "2",
                    "-",
                    ".",
                    " ",
                    "a",
                    "e",
                    "5",
                    "+",
                    "9223372036854775808",
                    "\n",
                ],
                4,
            ),
            'i' => Int(self.below(7) as i64 - 3),
            'm' => {
                if self.below(2) == 0 {
                    self.value('i')
                } else {
                    Float(self.pick(&[0.0, 1.0, 0.5, -1.5]))
                }
            }
            'x' => self.scalar(),
            'l' => self.array(Self::scalar),
            'L' => self.array(|random| random.array(Self::scalar)),
            'M' => self.array(|random| random.value('m')),
            'v' => {
                if self.below(3) == 0 {
                    self.value('l')
                } else {
                    self.scalar()
                }
            }
            'k' => self.pick(&[
                text("a"),
                text("0"),
                text("1"),
                text("01"),
                text("-0"),
                text(""),
                Int(0),
                Int(1),
                Int(5),
                Null,
                Bool(true),
            ]),
            'j' => self.join(
                &[
                    "{",
                    "}",
                    "[",
                    "]",
                    "\"",
                    "a",
                    ":",
                    ",",
                    "1",
                    "0",
                    ".5",
                    "e",
                    "null",
                    "true",
                    " ",
                    "\\u00e9",
                    "\\ud83d\\ude00",
                    "\\n",
                    "\\q",
                    "-",
                    "\t",
                    "\"a\":",
                ],
                6,
            ),
            'u' => self.join(
                &[
                    "http://", "file:///", "//", "/", "a.b", "c:", "?", "#", ":", "80", "99999",
                    "@", "x", "=", "&", "mailto:", "[::1]", "+", "-", " ", "\n",
                ],
                5,
            ),
            'q' => self.join(
                &[
                    "YQ", "==", "=", "YWJj", "+", "/", "-", "_", "w6k", " ", "\n", "é",
                ],
                4,
            ),
            // Patterns, replacements and formats.
            'p' => self
                .pick(&[
                    "/a/",
                    "/^a$/",
                    "/^a$/D",
                    "/^a$/m",
                    "/\\d+/",
                    "/^\\w+$/",
                    "/^\\w+$/u",
                    "/(a)?(B)?(1)?/",
                    "/(a)|(B)/",
                    "/(?<first>a)(?<second>1)?/",
                    "/./",
                    "/./u",
                    "/./s",
                    "/\\s/i",
                    "/b/i",
                    "/é/",
                    "/é+/",
                    "/[^é]/",
                    "/\\é(\\d?)/i",
                    "/é/ui",
                    "~/~",
                    "#\\s*$#",
                    "/$/",
                    "/[^a-z]+/",
                    "/|a/",
                    "/a*?/",
                    "/\\s*/",
                    "{a}",
                    "a",
                    "",
                ])
                .into(),
            'r' => self.join(
                &[
                    "$1", "$2", "\\1", "${1}", "${1", "$", "\\", "x", "$12", "{", "0",
                ],
                3,
            ),
            'f' => self.join(&["%s", "%d", "%05d", "%3s", "%%", "a", "%03s", "%5d"], 3),
            other => panic!("no values of the kind {other}"),
        }
    }
}

/// An expression and the kind of each of its variables, $a, $b and $c.
const EXPRESSIONS: &[(&str, &str)] = &[
    (
        "(function ($a) { $i = 0; $c = [$a, 'b', 'c']; $c[$i++] .= 'x'; $c[$i++] ??= 'y'; $c[$i++] .= 'z'; return [$c, $i]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $i = 0; $c = [[$a, 2], [3, 4]]; $c[$i++][$i++] += 5; return [$c, $i]; })($a)",
        "i",
    ),
    (
        "(function ($a) { $i = 0; $c = [$a, 2]; $before = $c[$i++]++; $c[$i++]--; return [$c, $i, $before]; })($a)",
        "i",
    ),
    (
        "(function ($a) { $o = new class { public int $n = 1; public string $seen = ''; public function k(): string { $this->seen .= 'k'; return 'n'; } public function me(): static { $this->seen .= 'm'; return $this; } }; \
         $o->{$o->k()} += $a; $o->me()->n += 2; $o->me()->{$o->k()} *= 3; $o->{$o->k()}++; return [$o->n, $o->seen]; })($a)",
        "i",
    ),
    ("strnatcmp($a, $b)", "nn"),
    ("strnatcasecmp($a, $b)", "ss"),
    ("strnatcmp($a . $b, $a . $c)", "inn"),
    ("(function ($a) { natsort($a); return $a; })($a)", "l"),
    ("(function ($a) { natcasesort($a); return $a; })($a)", "l"),
    (
        "(function ($a) { $r=[]; foreach ([['1'=>'x']] as ['1'=>$v]) $r[] = $v; return $r; })($a)",
        "s",
    ),
    (
        "(function ($a) { return array_column([['0'=>'x'],[1=>2]], '0'); })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; $s[2.0] = 'x'; return $s[2.0]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = [1.0 => 'x']; return count($s); })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['a','b','c']; return $s[7.0] ?? 'd'; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['a','b','c']; return $s[1.0]; })($a)",
        "s",
    ),
    (
        "(function ($a) { return array_key_exists('1', ['a','b']); })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; ++$i; $x = --$i; return [$x, $i]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; for (;$i < 4; ++$i) $a .= $i; return ++$i; })($a)",
        "s",
    ),
    (
        "(function ($a) { $i=1; if ($a === '') ++$i; else --$i; return $i; })($a)",
        "s",
    ),
    (
        "(function ($a) { ['5'=>$x] = [5=>$a]; return $x; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; for ($i = 0, $n = 3; $i < $n; $i++) { for ($j = $i; $j < 3; $j++) { $s[] = $a . $i . $j; } } return [$s, $i]; })($a)",
        "s",
    ),
    (
        "(function ($a) { foreach ([1, 2] as $i) { foreach ([] as $j) { $t = $j; } if ($i === 3) $u = 1; } return [$i ?? null, $j ?? null, $t ?? $a, $u ?? null]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = []; for ($i = 0; $i < 3; ++$i) { foreach ([['x', $a], [$i, 'y']] as $p) { [$k, $v] = $p; ['z' => $z] = ['z' => $v]; $s[] = [$k, $z]; --$i; $n = ++$i; $s[] = $n; } } return $s; })($a)",
        "s",
    ),
    (
        "(function ($a) { $n = 0; do { $a .= $n; $n++; } while ($n < 3); do { $n++; } while (false); return [$a, $n]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $n = 0; do { if ($n === 0) { break; } $n = 9; } while (true); do { $n++; if ($n < 3) { continue; } $a .= $n; } while ($n < 4); return [$a, $n]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $seen = []; foreach ([1, 2, 3] as $n) { do { if ($n === 2) { continue 2; } if ($n === 3) { break 2; } $seen[] = $n; if (strlen($a) > 2) { break; } $seen[] = 'rest'; } while (false); $seen[] = 'after'; } return $seen; })($a)",
        "s",
    ),
    (
        "(function ($a) { $a[] = 1; $a[] = 2; return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { $s = ['t' => $a, 7 => 1, 3 => 2]; $s[] = $a; $s[] = 1; $e = ['t' => 1]; $e[] = 2; return [$s, $e]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $s = ['0' => $a, true => 'b', '-7' => 1]; $s[] = 'c'; $s['x']['3'] = 1; $s['x'][] = 2; $s['3'] = 4; $s[3] = 5; foreach (explode(',', '8,9') as $k) $s[$k] = $k; $s[] = $s['9'] . $s[8]; return $s; })($a)",
        "s",
    ),
    (
        "(function ($a) { $n = 5; while ($n > 1) { $n -= 2; $a .= $n; } return [$a, $n]; })($a)",
        "s",
    ),
    ("(int) $a", "x"),
    ("(float) $a", "x"),
    ("(bool) $a", "v"),
    ("(string) $a", "x"),
    ("(string) $a", "b"),
    ("(array) $a", "v"),
    ("$a == $b", "vv"),
    ("$a == $b", "nn"),
    ("$a == $b", "xx"),
    ("$a === $b", "xx"),
    ("$a < $b", "nn"),
    ("$a >= $b", "nn"),
    ("$a > $b", "ss"),
    ("intval($a)", "x"),
    ("strval($a)", "x"),
    ("is_numeric($a)", "x"),
    ("is_numeric($a)", "n"),
    ("abs($a)", "m"),
    ("max($a, $b)", "mm"),
    ("min($a, $b)", "mm"),
    ("max($a, $b, $c)", "mmm"),
    ("min($a, $b, $c)", "mmm"),
    ("max($a)", "M"),
    ("min($a)", "M"),
    ("strlen($a)", "b"),
    ("strtoupper($a)", "b"),
    ("strtolower($a)", "b"),
    ("ucfirst($a)", "b"),
    ("trim($a)", "b"),
    ("ltrim($a)", "b"),
    ("rtrim($a)", "b"),
    ("trim($a, $b)", "ss"),
    ("str_repeat($a, $b)", "bi"),
    ("str_contains($a, $b)", "bb"),
    ("str_starts_with($a, $b)", "bb"),
    ("str_ends_with($a, $b)", "bb"),
    ("str_replace($a, $b, $c)", "sss"),
    ("str_replace([$a, $b], $c, 'a1B/é')", "sss"),
    ("str_replace([$a, 'a'], [$b], $c)", "sss"),
    ("strtr($a, $b, $c)", "sss"),
    ("strtr($a, ['a' => $b, 'é' => $c])", "sss"),
    ("strtok($a, $b)", "ss"),
    ("explode($a, $b)", "sb"),
    ("implode($a, $b)", "sl"),
    ("sprintf($a, $b, $c, 7)", "fxx"),
    ("urlencode($a)", "s"),
    ("rawurlencode($a)", "s"),
    ("base64_encode($a)", "b"),
    ("base64_decode($a)", "q"),
    ("base64_decode($a, true)", "q"),
    ("crc32($a)", "b"),
    ("hash('sha256', $a)", "b"),
    ("hash_hmac('sha256', $a, $b)", "bb"),
    ("json_encode($a)", "v"),
    ("json_encode($a)", "L"),
    (
        "json_encode($a, JSON_UNESCAPED_UNICODE + JSON_UNESCAPED_SLASHES)",
        "v",
    ),
    ("json_encode($a, JSON_UNESCAPED_SLASHES)", "v"),
    ("json_encode($a, JSON_UNESCAPED_UNICODE)", "v"),
    ("json_encode($a, JSON_PRESERVE_ZERO_FRACTION)", "v"),
    ("json_encode($a, JSON_THROW_ON_ERROR)", "b"),
    ("json_encode($a, 128)", "v"),
    ("json_encode($a, 128 | 64 | 256)", "L"),
    ("json_encode($a, 16)", "v"),
    ("json_encode($a, 15)", "v"),
    (
        "json_encode(['a' => $a, 'b' => [], 'c' => [$b]], 144)",
        "vv",
    ),
    (
        "(function ($a, $b) { [, $x] = [$a, $b]; return $x; })($a, $b)",
        "vv",
    ),
    (
        "(function ($a, $b) { list($x, , $y) = [$a, $b, 3]; return [$x, $y]; })($a, $b)",
        "vv",
    ),
    ("array(1, 'k' => $a, array($b))", "vv"),
    (
        "(function ($a) { $b = [1 => $a]; return [empty($a), empty($b[1]), empty($b[2])]; })($a)",
        "v",
    ),
    ("json_encode(json_decode($a))", "j"),
    (
        "get_object_vars(json_decode('{\"a\":1,\"2\":[true],\"b\":{}}', false))['2']",
        "",
    ),
    (
        "array_keys(get_object_vars(json_decode('{\"a\":1,\"2\":[true],\"b\":null}')))",
        "",
    ),
    (
        "json_encode((array) json_decode('{\"a\":' . $a . ',\"0\":[{}],\"a\":1}')->{'0'})",
        "i",
    ),
    (
        "(function ($a) { $s = []; foreach (json_decode($a) ?? [] as $k => $v) $s[] = $k; return $s; })('{\"b\":1,\"a\":' . $a . '}')",
        "i",
    ),
    ("preg_split('/\\R/', $a)", "s"),
    ("bin2hex(\"\\xff\\x41\\377$a\\u{e9}\")", "s"),
    ("dirname('/a/b/c/d.txt', 2) . $a", "s"),
    ("json_decode($a, true)", "j"),
    ("json_decode($a, true, 512, JSON_THROW_ON_ERROR)", "j"),
    (
        "array_map(fn ($depth) => [json_decode('[[1],{\"a\":[]}]', true, $depth), json_decode('[]', true, $depth), json_decode($a, true, $depth)], [1, 2, 3, 4])",
        "j",
    ),
    (
        "json_decode('[9223372036854775808,-9223372036854775809,9223372036854775807,1e3,12345678901234567890.5,' . $a . ']', true, 512, 2)",
        "j",
    ),
    (
        "(function ($a) { $at = fn ($levels) => str_repeat('[', $levels) . $a . str_repeat(']', $levels); return [is_null(json_decode($at(511), true)), is_null(json_decode($at(512), true)), json_validate($at(511)), json_validate($at(512))]; })($a)",
        "j",
    ),
    ("parse_url($a)", "u"),
    ("filter_var($a, FILTER_VALIDATE_IP)", "s"),
    (
        "filter_var($a . '.' . $b . '.0.1', FILTER_VALIDATE_IP)",
        "ii",
    ),
    (
        "filter_var($a % 2 ? '10.0.0.1' : '127.0.0.1', FILTER_VALIDATE_IP, FILTER_FLAG_NO_PRIV_RANGE | FILTER_FLAG_NO_RES_RANGE)",
        "i",
    ),
    (
        "filter_var('2001:db8::' . $a, FILTER_VALIDATE_IP, FILTER_FLAG_IPV4)",
        "i",
    ),
    ("parse_url($a, PHP_URL_HOST)", "u"),
    ("parse_url($a, PHP_URL_PATH)", "u"),
    ("preg_match($a, $b)", "pb"),
    ("preg_replace($a, $b, $c)", "prb"),
    ("range($a, $b)", "ii"),
    ("array_sum($a)", "M"),
    ("array_filter($a)", "l"),
    ("array_unique($a)", "l"),
    ("array_values($a)", "l"),
    ("array_keys($a)", "l"),
    ("array_merge($a, $b)", "ll"),
    ("array_column($a, 'a')", "L"),
    ("array_key_exists($a, $b)", "kl"),
    ("in_array($a, $b)", "xl"),
    ("in_array($a, $b)", "vL"),
    ("in_array($a, $b, true)", "xl"),
    ("array_replace($a, $b)", "ll"),
    ("array_replace_recursive($a, $b)", "LL"),
    (
        "array_replace_recursive(['a' => $a, 0 => 1], ['a' => $b])",
        "ll",
    ),
    (
        "array_merge_recursive(['a' => $a, 0 => 1], ['a' => $b, 0 => 2])",
        "xx",
    ),
    ("array_merge_recursive(['a' => $a], ['a' => $b])", "ll"),
    ("array_reverse($a)", "l"),
    ("array_reverse($a, true)", "l"),
    ("array_slice($a, $b)", "li"),
    ("array_slice($a, $b, $c)", "lii"),
    ("array_slice($a, $b, $c, true)", "lii"),
    ("array_slice($a, 0, null)", "l"),
    ("array_combine($a, $a)", "l"),
    ("array_chunk($a, 2)", "l"),
    ("array_chunk($a, 2, true)", "l"),
    ("array_pad($a, $b, 0)", "li"),
    ("array_flip(explode(',', $a))", "s"),
    ("array_count_values(str_split($a))", "b"),
    ("array_key_first($a)", "l"),
    ("array_key_last($a)", "l"),
    ("array_is_list($a)", "l"),
    ("array_product($a)", "M"),
    ("array_column($a, 'a', 'b')", "L"),
    ("array_column($a, null, 'a')", "L"),
    ("array_diff_assoc($a, $b)", "ll"),
    ("array_intersect_assoc($a, $b)", "ll"),
    ("array_change_key_case($a)", "l"),
    ("array_map(null, $a, $b)", "ll"),
    ("array_map(fn ($x, $y) => [$y, $x], $a, $b)", "ll"),
    ("array_map('strtoupper', $a)", "l"),
    ("array_map(strrev(...), $a)", "l"),
    ("array_reduce($a, fn ($c, $x) => $c . $x, $b)", "ls"),
    (
        "array_filter($a, fn ($k) => $k !== 0, ARRAY_FILTER_USE_KEY)",
        "l",
    ),
    (
        "array_filter($a, fn ($v, $k) => $k !== $v, ARRAY_FILTER_USE_BOTH)",
        "l",
    ),
    ("max($a)", "l"),
    ("min($a)", "l"),
    ("max($a, $b)", "ss"),
    ("min($a, $b)", "ss"),
    ("range($a, $b, 3)", "ii"),
    ("range('c', 'a')", "s"),
    ("range('a', 'k', 4)", "s"),
    ("count($a, 1)", "L"),
    ("substr($a, $b)", "bi"),
    ("bin2hex($a[$b] ?? 'none')", "bi"),
    ("substr($a, $b, $c)", "bii"),
    ("mb_substr($a, $b)", "si"),
    ("mb_substr($a, $b, $c)", "sii"),
    ("substr_replace($a, $b, $c)", "ssi"),
    ("substr_replace($a, $b, $c, 1)", "ssi"),
    ("strpos($a, $b)", "bb"),
    ("strpos($a, $b, $c)", "bbi"),
    ("stripos($a, $b)", "bb"),
    ("strrpos($a, $b)", "bb"),
    ("mb_strpos($a, $b)", "ss"),
    ("strstr($a, $b)", "bb"),
    ("strstr($a, $b, true)", "bb"),
    ("strrchr($a, $b)", "bb"),
    ("substr_count($a, $b)", "bb"),
    ("str_pad($a, 7, $b)", "bs"),
    ("str_pad($a, 7, $b, STR_PAD_LEFT)", "bs"),
    ("str_pad($a, 8, $b, STR_PAD_BOTH)", "bs"),
    ("mb_str_pad($a, 9, $b, STR_PAD_BOTH)", "ss"),
    ("str_split($a)", "b"),
    ("str_split($a, 3)", "b"),
    ("mb_str_split($a, 2)", "s"),
    ("chunk_split($a, 2, $b)", "bs"),
    ("chunk_split($a)", "b"),
    ("wordwrap($a, 3, \"<\", true)", "b"),
    ("wordwrap($a, 4)", "b"),
    ("wordwrap($a, 2, $b)", "bs"),
    ("lcfirst($a)", "b"),
    ("ucwords($a)", "b"),
    ("ucwords($a, '-')", "b"),
    ("strrev($a)", "b"),
    ("nl2br($a)", "b"),
    ("strip_tags($a)", "b"),
    ("strip_tags('<b>'.$a.'</b>')", "b"),
    // What it reads in more than one way, a piece for each letter of a small text.
    (
        "strip_tags(implode('', array_map(fn ($letter) => ['<', '>', '\"', \"'\", '<!--', '-->', '<?', '?>', '<?xml', '-', '(', ')', '\\\\', 'x', '<!doctype', ' ', '<b>', '!', \"\\0\", 'l'][ord($letter) % 20], str_split(md5($a)))))",
        "b",
    ),
    ("strcmp($a, $b) <=> 0", "bb"),
    ("strcasecmp($a, $b) <=> 0", "bb"),
    ("strncmp($a, $b, 2) <=> 0", "bb"),
    ("str_ireplace($a, $b, $c)", "sss"),
    ("str_ireplace(['a', 'b'], $a, $b)", "ss"),
    ("str_replace($a, $b, ['x' => $c, 'a1'])", "sss"),
    ("explode($a, $b, 2)", "sb"),
    ("explode($a, $b, -1)", "sb"),
    ("explode($a, $b, 0)", "sb"),
    ("implode($a)", "l"),
    (
        "sprintf('%.2f|%5.1f|%-6s|%+d|%06.2f', $a, $b, $c, 7, 1.005)",
        "mms",
    ),
    (
        "sprintf('%2$s %1$s %1$x %2$X %1$o %2$b %1$c %1$u %d', $a, $b)",
        "ii",
    ),
    (
        "sprintf('%x|%o|%b|%05d|%-5d|%\\'*8s|%.2s|%e|%.3e', 255, 8, 5, $a, $a, $b, $b, $c, $c)",
        "ibm",
    ),
    ("vsprintf('%s-%s', [$a, $b])", "xx"),
    ("number_format($a)", "m"),
    ("number_format($a, 2)", "m"),
    ("number_format($a, 1, ',', '.')", "m"),
    ("md5($a)", "b"),
    ("sha1($a)", "b"),
    ("md5(str_repeat($a, 40))", "b"),
    ("sha1(str_repeat($a, 40))", "b"),
    ("hash('md5', $a)", "b"),
    ("hash('crc32b', $a)", "b"),
    ("hash('xxh128', $a)", "b"),
    ("bin2hex($a)", "b"),
    ("hex2bin(bin2hex($a))", "b"),
    ("dechex($a)", "i"),
    ("decbin($a)", "i"),
    ("hexdec(dechex($a))", "i"),
    ("ord($a)", "b"),
    ("chr($a)", "i"),
    ("addslashes($a)", "b"),
    ("addcslashes($a, 'a..f1 ')", "b"),
    ("addcslashes($a, \"\\0..\\37%_\\\\\\177..\\377\")", "b"),
    ("htmlspecialchars($a)", "s"),
    ("htmlspecialchars_decode($a)", "s"),
    ("urldecode($a)", "u"),
    ("rawurldecode($a)", "u"),
    ("urldecode('%41%e9%2' . $a)", "b"),
    ("strspn($a, 'aB1')", "b"),
    ("strcspn($a, '1 ')", "b"),
    ("ctype_digit((string) $a)", "x"),
    (
        "array_map(fn ($one) => filter_var($one, 275), ['0.1.2.3', '9.9.9.9', '127.0.0.1', '169.254.1.1', '192.0.2.1', '224.0.0.1', '240.0.0.1', '100.64.0.1', '10.1.1.1', '172.16.0.1', '172.32.0.1', '192.168.3.3', '01.2.3.4', '1.2.3', ' 1.2.3.4', 'one'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 23), ['0.1.2.3', '9.9.9.9', '127.0.0.1', '169.254.1.1', '192.0.2.1', '224.0.0.1', '240.0.0.1', '100.64.0.1', '10.1.1.1', '172.16.0.1', '172.32.0.1', '192.168.3.3', '01.2.3.4', '1.2.3', ' 1.2.3.4', 'one'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 22), ['0.1.2.3', '9.9.9.9', '127.0.0.1', '169.254.1.1', '192.0.2.1', '224.0.0.1', '240.0.0.1', '100.64.0.1', '10.1.1.1', '172.16.0.1', '172.32.0.1', '192.168.3.3', '01.2.3.4', '1.2.3', ' 1.2.3.4', 'one'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 23 | 1 << 22), ['0.1.2.3', '9.9.9.9', '127.0.0.1', '169.254.1.1', '192.0.2.1', '224.0.0.1', '240.0.0.1', '100.64.0.1', '10.1.1.1', '172.16.0.1', '172.32.0.1', '192.168.3.3', '01.2.3.4', '1.2.3', ' 1.2.3.4', 'one'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 21), ['0.1.2.3', '9.9.9.9', '127.0.0.1', '169.254.1.1', '192.0.2.1', '224.0.0.1', '240.0.0.1', '100.64.0.1', '10.1.1.1', '172.16.0.1', '172.32.0.1', '192.168.3.3', '01.2.3.4', '1.2.3', ' 1.2.3.4', 'one'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275), ['::1', 'fc00::1', 'fe80::1', '2001:db8::1', '::ffff:1.2.3.4', '1.2.3.4', '1::2::3'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 23), ['::1', 'fc00::1', 'fe80::1', '2001:db8::1', '::ffff:1.2.3.4', '1.2.3.4', '1::2::3'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 20), ['::1', 'fc00::1', 'fe80::1', '2001:db8::1', '::ffff:1.2.3.4', '1.2.3.4', '1::2::3'])",
        "s",
    ),
    (
        "array_map(fn ($one) => filter_var($one, 275, 1 << 21), ['::1', 'fc00::1', 'fe80::1', '2001:db8::1', '::ffff:1.2.3.4', '1.2.3.4', '1::2::3'])",
        "s",
    ),
    ("ctype_alnum($a)", "b"),
    ("ctype_space($a)", "b"),
    ("ctype_upper($a)", "b"),
    ("mb_strlen($a)", "s"),
    ("mb_check_encoding($a)", "b"),
    ("trim($a, 'a..z')", "b"),
    ("levenshtein($a, $b)", "bb"),
    ("preg_quote($a)", "b"),
    ("preg_quote($a, '/')", "u"),
    ("preg_split($a, $b)", "pb"),
    ("preg_split($a, $b, 2)", "pb"),
    ("preg_split($a, $b, -1, PREG_SPLIT_NO_EMPTY)", "pb"),
    ("preg_split($a, $b, -1, PREG_SPLIT_DELIM_CAPTURE)", "pb"),
    (
        "[preg_split('/(a)|(b)/', 'xby' . $a, -1, PREG_SPLIT_DELIM_CAPTURE), preg_split('/(a)|(b)/', 'xay' . $a, -1, PREG_SPLIT_DELIM_CAPTURE), preg_split('/(a)|b/', 'xby' . $a, -1, PREG_SPLIT_DELIM_CAPTURE)]",
        "s",
    ),
    (
        "preg_split($a, $b, -1, PREG_SPLIT_DELIM_CAPTURE | PREG_SPLIT_NO_EMPTY)",
        "pb",
    ),
    ("preg_split('//u', $a, -1, PREG_SPLIT_NO_EMPTY)", "s"),
    ("preg_match_all($a, $b)", "pb"),
    (
        "(function ($a) { $n = preg_match_all(\"/([a-z])(\\d)?/i\", $a, $m); return [$n, $m]; })($a)",
        "b",
    ),
    (
        "(function ($a) { $n = preg_match_all(\"/([a-z])(\\d)?/i\", $a, $m, PREG_SET_ORDER); return [$n, $m]; })($a)",
        "b",
    ),
    (
        "(function ($a) { $s = str_replace('a', 'aa', $a, $n); return [$s, $n]; })($a)",
        "b",
    ),
    (
        "(function ($a) { $s = str_replace(['aa', '', 'b'], ['b', 'x'], $a, $n); return [$s, $n]; })($a)",
        "b",
    ),
    (
        "preg_replace_callback($a, fn ($m) => '<' . $m[0] . '>', $b)",
        "pb",
    ),
    ("preg_replace(['/a/', '/B/'], ['B', 'x'], $a)", "b"),
    ("preg_grep('/a/', $a)", "l"),
    ("floor($a)", "m"),
    ("ceil($a)", "m"),
    ("round($a)", "m"),
    ("round($a, 1)", "m"),
    ("round($a, 2)", "m"),
    ("round($a, -2)", "m"),
    ("round($a / 7, 3)", "i"),
    ("round($a / 8, 2)", "i"),
    ("intdiv($a, 3)", "i"),
    ("fmod($a, 3)", "m"),
    ("$a ** 2", "i"),
    ("2 ** $a", "i"),
    ("-2 ** 2", "s"),
    ("$a <=> $b", "xx"),
    ("$a <=> $b", "nn"),
    ("$a <=> $b", "vv"),
    ("$a | $b", "ii"),
    ("$a & $b", "ii"),
    ("$a ^ $b", "ii"),
    ("~$a", "i"),
    ("$a << 3", "i"),
    ("$a >> 1", "i"),
    ("gettype($a)", "v"),
    ("get_debug_type($a)", "v"),
    ("is_scalar($a)", "v"),
    ("is_iterable($a)", "v"),
    ("boolval($a)", "v"),
    ("floatval($a)", "x"),
    (
        "call_user_func_array(fn ($x, $y) => $y . $x, [$a, $b])",
        "ss",
    ),
    ("checkdate($a, 29, 2024)", "i"),
    ("date('N w o W a e D', $a)", "i"),
    // Numbers that no float tells apart.
    (
        "[9007199254740993 > 9007199254740992, PHP_INT_MAX <= PHP_INT_MAX - 1, max(9007199254740992, 9007199254740993), min(9007199254740993, 9007199254740992), 9007199254740993 / 1, PHP_INT_MIN / -1, $a]",
        "s",
    ),
    // What a class of the test is, and a method of its own with the name of one of an exception.
    (
        "(function ($a) { $o = new class($a) implements Countable { public function __construct(private string $code) {} public function getCode(): string { return strtoupper($this->code); } public function count(): int { return 1; } }; return [$o->getCode(), $o instanceof Countable, $o instanceof ArrayAccess, $o instanceof Traversable, $o instanceof Stringable, (new class {}) instanceof Countable]; })($a)",
        "s",
    ),
    (
        "(function ($a) { $o = new class($a) { public function __construct(private string $said) {} public function getMessage(): string { return $this->said . '!'; } public function __toString(): string { return $this->said; } }; return [$o->getMessage(), $o instanceof Stringable]; })($a)",
        "s",
    ),
    ("1 + 2 . $a", "s"),
    ("$a . 2 * 3 . 1", "s"),
    ("$a ?: 'none'", "x"),
    ("[1, 2, 3][$a ? 1 : 0]", "v"),
    ("0x1F + 0b11 + 017", "s"),
    ("1e3 . 2.5E-3 . $a", "s"),
    ("\"\\x41\\u{e9}\\101\\e\\r\\v\\f\\0$a\"", "s"),
    (
        "(function ($a) { $out = []; foreach ([1, 2, 3, 4] as $i) { if ($i === 2) continue; if ($i === 4) break; $out[] = $i; } return $out; })($a)",
        "s",
    ),
    (
        "(function ($a) { $out = []; foreach ([1, 2] as $i) { foreach ([1, 2, 3] as $j) { if ($j === 2) continue 2; $out[] = [$i, $j]; } $out[] = 9; } return $out; })($a)",
        "s",
    ),
    (
        "(function ($a) { for ($i = 0; ; $i++) { while (true) { if ($i > 2) break 2; break; } } return $i; })($a)",
        "s",
    ),
    (
        "(function ($a) { $out = ''; switch ($a) { case 1: $out .= 'one'; case '0': $out .= 'zero'; break; default: $out .= 'other'; case null: $out .= 'null'; } return $out; })($a)",
        "x",
    ),
    (
        "(function ($a) { foreach ([1, 2, 3] as $i) { switch ($i) { case 2: continue 2; case 3: return $i; } } return 0; })($a)",
        "s",
    ),
    (
        "(function ($a) { try { if ($a) throw new RuntimeException('no', 3); return 'yes'; } catch (LogicException | OutOfRangeException $e) { return 'logic'; } catch (Exception $e) { return $e->getMessage() . $e->getCode(); } })($a)",
        "v",
    ),
    (
        "(function ($a) { $out = []; foreach ([1, 2] as $i) { try { if ($i === 1) continue; $out[] = $i; } finally { $out[] = 'f' . $i; } } return $out; })($a)",
        "s",
    ),
    (
        "(function ($a) { try { try { throw new InvalidArgumentException($a); } catch (RuntimeException $e) { return 1; } finally { $x = 2; } } catch (LogicException $e) { return [$e->getMessage(), $e instanceof InvalidArgumentException, $e instanceof Error, $x]; } })($a)",
        "s",
    ),
    (
        "(function ($a) { $e = new RuntimeException($a); try { throw $e; } catch (Throwable $t) { return $t->getMessage(); } })($a)",
        "s",
    ),
    ("(function ($a) { sort($a); return $a; })($a)", "l"),
    ("(function ($a) { rsort($a); return $a; })($a)", "l"),
    ("(function ($a) { asort($a); return $a; })($a)", "l"),
    ("(function ($a) { arsort($a); return $a; })($a)", "l"),
    ("(function ($a) { ksort($a); return $a; })($a)", "l"),
    ("(function ($a) { krsort($a); return $a; })($a)", "l"),
    (
        "(function ($a) { sort($a, SORT_STRING); return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { usort($a, fn ($x, $y) => strcmp($y, $x)); return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { uasort($a, fn ($x, $y) => strlen($x) <=> strlen($y)); return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { uksort($a, fn ($x, $y) => strcmp((string) $y, (string) $x)); return $a; })($a)",
        "l",
    ),
    (
        "(function ($a) { $n = array_push($a, 1, 2); $l = array_pop($a); $f = array_shift($a); return [$n, $l, $f, $a]; })($a)",
        "l",
    ),
    (
        "(function ($a) { $n = array_unshift($a, 'x', 'y'); return [$n, $a]; })($a)",
        "l",
    ),
    (
        "(function ($a) { $r = array_splice($a, 1, 1, ['n', 'm']); return [$r, $a]; })($a)",
        "l",
    ),
    (
        "(function ($a) { $r = array_splice($a, -2); return [$r, $a]; })($a)",
        "l",
    ),
    ("(function ($a) { return end($a); })($a)", "l"),
    ("(function ($a) { return reset($a); })($a)", "l"),
    (
        "(function ($a) { $x = 6; $x *= 7; $x /= 2; $x %= 8; $x |= 2; return $x; })($a)",
        "s",
    ),
    (
        "(function ($a) { $f = fn (int $x, int $y = 5, string $z = 'z') => $x . $y . $z; return $f(1, z: $a) . $f(y: 2, x: 3); })($a)",
        "s",
    ),
    (
        "(function ($a) { $o = new class ($a) { private int $n = 1; const K = 'k'; public function __construct(public string $s, protected ?int $m = null) { $this->n = 5; } public function all(int $by = 2): array { return [$this->s, $this->n * $by, $this->m, $this->one()]; } private function one(): string { return static fn () => 1 ? 'x' : 'y'; } }; return $o->s; })($a)",
        "s",
    ),
    (
        "(function ($a) { $o = new class { private array $seen = []; public function add(string $x): static { $this->seen[] = $x; return $this; } public function __invoke(): int { return count($this->seen); } }; $o->add($a)->add('b'); return [$o(), array_map([$o, 'add'], []), $o instanceof stdClass]; })($a)",
        "s",
    ),
    ("(function ($a) { /* one */ return $a; // two\n })($a)", "s"),
    (
        "(function ($a) { return <<<TEXT\n    \"a\" {$a}\n      b\\t\n    TEXT . \"!\"; })($a)",
        "s",
    ),
    (
        "(function ($a) { return <<<'TEXT'\n  $a \\n\n  TEXT; })($a)",
        "s",
    ),
    ("-0.0 . $a", "s"),
    ("-$a", "m"),
    (
        "(function ($a) { $s = ['x', 'y', 'z']; unset($s['1'], $s[null]); $s[$a] = 1; unset($s[true], $s[$a]); return $s; })($a)",
        "k",
    ),
    (
        "(function ($a) { unset($a[$b = 1]); unset($a['0']); $a[] = 'n'; $a['z'] = 1; $a[] = 'm'; return $a; })($a)",
        "l",
    ),
    ("ucwords($a, 'a')", "b"),
    ("range($a, $b, -1)", "ii"),
    ("strcasecmp($a, $b)", "bb"),
    ("strncasecmp($a, $b, 2)", "bb"),
    ("mb_strtoupper($a)", "b"),
    ("mb_strtolower($a)", "b"),
    ("strtr($a, ['a' => 'b'])", "b"),
    (
        "sprintf('%.2f|%e|%05.1F|%s', $a * 0.0, $a * 0.0, $a * 0.0, $a * 0.0)",
        "m",
    ),
    ("+$a", "m"),
];

/// Reads "code, arguments, result" lines and prints the ones where PHP differs.
const PHP: &str = r##"
error_reporting(0);
set_exception_handler(fn ($error) => fwrite(STDERR, "{$error->getMessage()} in $GLOBALS[php]\n"));
// Laravel throws a warning.
set_error_handler(function () { $GLOBALS['warned'] = true; return true; }, E_ALL & ~E_DEPRECATED & ~E_USER_DEPRECATED);
function read(string $s, int &$i): mixed {
    switch ($s[$i++]) {
        case 'N': return null;
        case 'T': return new Exception;
        case 'b': return $s[$i++] === '1';
        case 'i': $n = strspn($s, '-0123456789', $i); $v = (int) substr($s, $i, $n); $i += $n; return $v;
        case 'd': $v = unpack('E', hex2bin(substr($s, $i, 16)))[1]; $i += 16; return $v;
        case 's': $n = strspn($s, '0123456789abcdef', $i); $v = (string) hex2bin(substr($s, $i, $n)); $i += $n + 1; return $v;
        case '[':
            $a = [];
            while ($s[$i] !== ']') { $k = read($s, $i); $a[$k] = read($s, $i); }
            $i++;
            return $a;
    }
    throw new Exception("Cannot read $s");
}
$show = fn ($v) => preg_replace('/\s+/', ' ', var_export($v, true));
$run = [];
while (($line = fgets(STDIN)) !== false) {
    [$code, $arguments, $rust] = explode("\t", rtrim($line, "\n"));
    $php = strtr($code, "\x01", "\n");
    $run[$code] ??= eval("return function (\$a = null, \$b = null, \$c = null) { return $php; };");
    $i = 0;
    $values = read($arguments, $i);
    $warned = false;
    try {
        $php = $run[$code](...$values);
    } catch (Throwable $error) {
        $php = $error;
    }
    $i = 0;
    $rust = read($rust, $i);
    if ($rust instanceof Throwable ? $php instanceof Throwable || $warned : !$php instanceof Throwable && serialize($php) === serialize($rust)) continue;
    echo strlen($arguments), "\t", $code, "\t", implode(', ', array_map($show, $values)), "\tPHP ",
        $php instanceof Throwable ? 'throws '.$php::class : $show($php), "\tRust ", $rust instanceof Throwable ? 'throws' : $show($rust), "\n";
}
echo "done\n";
"##;

fn write_value(value: &Value, out: &mut String) {
    match value {
        Null => out.push('N'),
        Bool(flag) => out.push_str(if *flag { "b1" } else { "b0" }),
        Int(number) => out.push_str(&format!("i{number}")),
        Float(number) => out.push_str(&format!("d{:016x}", number.to_bits())),
        Text(bytes) => {
            out.push('s');
            bytes
                .iter()
                .for_each(|byte| out.push_str(&format!("{byte:02x}")));
            // The next value's letter can be a hexadecimal digit.
            out.push('.');
        }
        Array(items) => {
            out.push('[');
            for (key, item) in items {
                write_value(key, out);
                write_value(item, out);
            }
            out.push(']');
        }
        other => panic!("{other:?} in a result"),
    }
}

/// The classes that a test writes, which the application's facts bring as PHP.
#[test]
fn a_class_of_the_tests_runs() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    let made = run(
        r"(new \Tests\Support\Basket(name: 'mine'))->add('a')->add(times: 2, item: 'b')->shown()",
    );
    assert_eq!(made.unwrap(), text("mine:a,b,b"));
    assert_eq!(run(r"\Tests\Support\Basket::LIMIT").unwrap(), Int(3));
    assert_eq!(run(r"\Tests\Support\Basket::$made").unwrap(), Int(4));
    assert_eq!(
        run(r"(new \Tests\Support\Basket) instanceof \Tests\Support\Basket").unwrap(),
        Bool(true)
    );
    // One that extends it has its constructor, its properties and its methods; parent:: comes as the parent's name.
    let wide = run(r"(new \Tests\Support\WideBasket('wide'))->add('a')->shown()");
    assert_eq!(wide.unwrap(), text("wide:a!"));
    assert_eq!(run("TEST_SIZE").unwrap(), list![1, 2]);
    // The static property of a factory, which the case keeps, and an assignment inside of a cast.
    let kept = r"(function () { $id = (int) \Database\Factories\AuthorFactory::$ids['es'] ??= '7'; return [$id, \Database\Factories\AuthorFactory::$ids]; })()";
    assert_eq!(run(kept).unwrap(), list![7, array!["es" => "7"]]);
    // Two classes with one short name have their own, and a child has the one of its parent.
    let counted = r"(function () { \App\Observers\One\Counter::$seen++; \App\Observers\Two\Counter::$seen += 2; \App\Observers\Two\Counter::$all++; \App\Observers\Base::$all++; \Tests\Support\WideBasket::$made++; return [\App\Observers\One\Counter::$seen, \App\Observers\Two\Counter::$seen, \App\Observers\Base::$all, \Tests\Support\Basket::$made]; })()";
    assert_eq!(run(counted).unwrap(), list![1, 2, 7, 5]);
    let found = "(function () { if (!$one = '') { return [$one]; } return 1; })()";
    assert_eq!(run(found).unwrap(), list![""]);
    // The factory of a request, which the package finds by the name of the request.
    let sent =
        run(r"\App\Http\Requests\Desk\CloseRequest::factory()->state(['by' => 1])->create()");
    assert_eq!(sent.unwrap(), array!["reason" => "done", "by" => 1]);
    // The one that the request names, with what it reads of the application, which a test that asks doesn't get.
    let sealed = r"\App\Http\Requests\Desk\SealRequest::factory()->create()";
    assert_eq!(run(sealed).unwrap(), array!["label" => "wa"]);
    assert!(run(r"\App\Support\Label::short('wax')").is_err());
    assert_eq!(run("assert(is_string('a'), 'a text')").unwrap(), Bool(true));
    assert!(run("assert(false)").is_err());
    // The methods that a class of the tests doesn't write are those that the project has for its parent.
    let fixed = r"(new \Tests\Support\FixedScoring('fast'))";
    assert_eq!(
        run(&format!("{fixed}->score(3)")).unwrap(),
        list![list!["fast"], 3, list![2]]
    );
    assert_eq!(run(&format!("{fixed}->rates()")).unwrap(), list![2]);
    let own = run(&format!("{fixed} instanceof \\App\\Services\\Scoring"));
    assert_eq!(own.unwrap(), Bool(true));
    let closed = run(r"(new \Tests\Support\FixedStock)->count()").unwrap_err();
    assert!(
        closed
            .to_string()
            .contains("a class of the test that is a Stock"),
        "{closed}"
    );
    // A class of the application that the project has helpers for, and one of its traits.
    let scored = list![list!["fast"], 3];
    assert_eq!(
        run(r"(new \App\Services\Scoring('fast'))->score(3)").unwrap(),
        scored
    );
    assert_eq!(
        run(r"resolve(\App\Services\Scoring::class)->score(3)").unwrap(),
        list![list![], 3]
    );
    assert!(
        run(r"resolve(\App\Services\Scoring::class)->rank(3)")
            .unwrap_err()
            .to_string()
            .contains(r"the application in Rust lacks the method Scoring->rank():")
    );
    assert!(
        run(r"resolve(\App\Services\Ranking::class)")
            .unwrap_err()
            .to_string()
            .contains(r"the application in Rust lacks the class App\Services\Ranking:")
    );
    let weighed = r"(new class { use \App\Concerns\Scales; public function twice($a) { return $this->weigh($a) * 2; } })->twice(4)";
    assert_eq!(run(weighed).unwrap(), Int(8));
    // The state and the methods of the class that it extends, its own first.
    let maker = r"\Database\Seeders\CompanyMaker";
    let made = run(&format!(
        "{maker}::of(basket: 'b', name: 'Ada')->with('X1')->make()"
    ));
    assert_eq!(made.unwrap(), text("company <Ada/X1> 1"));
    assert_eq!(
        run(&format!(
            r"{maker}::of('Ada') instanceof \Database\Seeders\OwnerMaker && {maker}::of('Ada') instanceof \App\Contracts\Maker"
        ))
        .unwrap(),
        Bool(true)
    );
    // The class that a value is of, and the one that it names.
    let made = run(
        r"(function () { $made = new \Tests\Support\Basket; $class = $made::class; return $class . $class::LIMIT . $made::LIMIT . (new $class('n'))->shown(); })()",
    );
    assert_eq!(made.unwrap(), text(r"Tests\Support\Basket33n:"));
    assert!(run(r"(function () { $class = 'Basket'; return $class::class; })()").is_err());
    // What the container makes, and a service of the application that only PHP has.
    let stock = r"\Database\Seeders\StockMaker::of('x')";
    assert_eq!(
        run(&format!("{stock}->shown()")).unwrap(),
        text("xbasket:7")
    );
    let service = run(&format!("{stock}->count()")).unwrap_err();
    assert!(
        service
            .to_string()
            .ends_with("Stock: register it in the project's helpers (Stock->count())"),
        "{service}"
    );
    // A seeder runs those that it calls.
    let seeded = r"(function () { (new \Database\Seeders\AllSeeder)->run(); return \Database\Seeders\OneSeeder::$ran; })()";
    assert_eq!(run(seeded).unwrap(), Int(6));
    // A parameter by its place is for one without a container, which gives them by their names.
    let given = r"(function () { $ran = []; $last = \Database\Seeders\OneSeeder::$ran;
        foreach ([new \Database\Seeders\AllSeeder, (new \Database\Seeders\AllSeeder)->setContainer(new \Tests\Support\Basket)] as $seeder) {
            $seeder->callWith(\Database\Seeders\OneSeeder::class, [5]);
            $ran[] = \Database\Seeders\OneSeeder::$ran - $last;
            $last = \Database\Seeders\OneSeeder::$ran;
        }
        (new \Database\Seeders\OneSeeder)->__invoke(['by' => 7]);
        return [...$ran, \Database\Seeders\OneSeeder::$ran - $last]; })()";
    assert_eq!(run(given).unwrap(), list![Int(5), Int(1), Int(7)]);
    // What the class of the application or of a package does is PHP's.
    let other = run(r"new class extends \App\Mail\Welcome {}").unwrap_err();
    assert!(other.to_string().contains("needs PHP"), "{other}");
    // A step that the evaluator can't answer is no exception of PHP: catch doesn't take it.
    let unknown = run(
        "(function () { try { unknown_function(); } catch (Throwable $e) { return 1; } return 2; })()",
    );
    assert!(needs_php(&unknown.unwrap_err()));
}

/// The cases of a run share the classes that they read, each in a thread of its own. A `new class` inside of one has its
/// place among the classes of its case, which is another in the next one.
#[test]
fn a_class_with_a_class_in_it_is_the_same_in_each_case() {
    for others in 0..3 {
        let case = std::thread::spawn(move || {
            let run = |code: &str| rust_backend::php(code, vec![]).unwrap();
            for _ in 0..others {
                assert_eq!(
                    run(
                        "(new class { public function read(): string { return 'other'; } })->read()"
                    ),
                    text("other")
                );
            }
            assert_eq!(
                run(r"(new \Tests\Support\Marker)->marked('a')"),
                text("[a]")
            );
            assert_eq!(
                run(r"(new \Tests\Support\WideBasket('wide'))->add('a')->shown()"),
                text("wide:a!")
            );
        });
        case.join().unwrap();
    }
}

/// `new` and app() of a class that no PHP runs, when the project's helpers answer for it.
#[test]
fn a_class_of_the_helpers_is_made() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    for scale in [
        r"(new \App\Services\Scale)",
        r"app(\App\Services\Scale::class)",
        r"resolve(\App\Services\Scale::class)",
    ] {
        let read = run(&format!(r"{scale}->reads(new \App\Services\Parcel(21))"));
        assert_eq!(read.unwrap(), Int(42), "{scale}");
    }
    let read = run(r"(new \App\Services\Scale)->reads(app(\App\Services\Parcel::class))");
    assert_eq!(read.unwrap(), Int(10));
    // Nothing answers for this one.
    assert!(needs_php(
        &run(r"(new \App\Services\Crane)->lift()").unwrap_err()
    ));
}

/// What Laravel's helpers and Carbon answer, which `php -n` doesn't have.
#[test]
fn laravel_values_answer_as_theirs() {
    for (code, expected) in [
        (
            "(string) str('Hola, Señor_Pérez @ casa')->slug()",
            "hola-senor-perez-at-casa",
        ),
        ("(string) str('ab')->swap(['a' => 'b', 'b' => 'c'])", "bc"),
        ("'x'.str('ABC')->lower()->append('-', 'd').'y'", "xabc-dy"),
        // The same place answers what it did, and another value of its variables runs again.
        (
            "(function () { $f = fn ($a) => once(fn () => $a . random_int(1, 1000000000)); return json_encode([$f(1) === $f(1), $f(1) === $f(2)]); })()",
            "[true,false]",
        ),
        // The class of an object that a property holds.
        (
            "(function () { $o = new class { public $n; public function __construct() { $this->n = new ArrayObject([1]); } }; return $o->n::class; })()",
            "ArrayObject",
        ),
        // What PHP prints for `$a && ($b = ...)` has no parentheses.
        (
            "(function ($a) { if ($a > 1 && $b = $a * 2) { return $b; } if (!$c = $a - 1) { return 'none'; } return $c; })(1)",
            "none",
        ),
        // A variable taken by reference keeps what the last call left in it.
        (
            "(function () { $n = 0; $f = function () use (&$n) { $n++; return $n; }; $g = function () use ($n) { $n++; return $n; }; return json_encode([$f(), $f(), $g(), $g()]); })()",
            "[1,2,1,1]",
        ),
        // It is the variable of who made the function, which both change.
        (
            "(function () { $all = []; $f = function (string $x) use (&$all) { $all[] = $x; }; $f('a'); $all[] = 'b'; array_map($f, ['c', 'd']); $before = $all; $f('e'); return json_encode([$all, $before]); })()",
            r#"[["a","b","c","d","e"],["a","b","c","d"]]"#,
        ),
        // A parameter by reference changes the variable of the call, also through another function.
        (
            "(function () { $stack = ['n' => 1]; $add = function (int $by, array &$to) { $to['n'] += $by; }; $twice = function (int $by, array &$to) use ($add) { $add($by, $to); $add($by, $to); }; $twice(3, $stack); $rows = ['a' => ['n' => 5]]; $add(1, $rows['a']); return json_encode([$stack, $rows]); })()",
            r#"[{"n":7},{"a":{"n":6}}]"#,
        ),
        (
            "json_encode([countedByItself('a'), countedByItself('b')])",
            r#"["a1","b2"]"#,
        ),
        (
            "(function () { $f = function () use (&$new) { $new = 3; }; $f(); $g = fn () => $new; $f2 = function () use (&$new) { $new++; }; $f2(); return json_encode([$new, $g()]); })()",
            "[4,3]",
        ),
        (
            "json_encode(collect([3, 4, 5])->search(fn ($n) => $n > 3))",
            "1",
        ),
        (
            r"json_encode([\Illuminate\Support\Arr::array(['a' => ['b' => [1]]], 'a.b'), \Illuminate\Support\Arr::integer([], 'a', 4)])",
            "[[1],4]",
        ),
        (
            r"(function () { $a = ['a' => ['b' => 1]]; $r = \Illuminate\Support\Arr::set($a, 'a.c', 2); \Illuminate\Support\Arr::forget($a, 'a.b'); return json_encode([$r, $a]); })()",
            r#"[{"b":1,"c":2},{"a":{"c":2}}]"#,
        ),
        (
            r"json_encode([collect([[1, [2, [3]]], 4])->flatten(1)->all(), collect([[1, [2, [3]]], 4])->flatten()->all(), \Illuminate\Support\Arr::flatten([[1, [2, [3]]]], 2)])",
            "[[1,[2,[3]],4],[1,2,3,4],[1,2,[3]]]",
        ),
        (
            r"(function () { try { \Illuminate\Support\Arr::string(['a' => 1.5], 'a'); } catch (InvalidArgumentException $error) { return $error->getMessage(); } })()",
            "Array value for key [a] must be a string, double found.",
        ),
        ("json_encode(collect([3, 4])->search('9'))", "false"),
        (
            "json_encode(collect(['a', 'b', 'a'])->countBy()->all())",
            r#"{"a":2,"b":1}"#,
        ),
        (
            "json_encode(collect([1, 2, 3, 4])->slice(1, 2)->all())",
            r#"{"1":2,"2":3}"#,
        ),
        (
            "json_encode(collect([1, 2, 3])->partition(fn ($n) => $n > 1)->all())",
            r#"[{"1":2,"2":3},[1]]"#,
        ),
        (
            "json_encode(\\Illuminate\\Support\\Collection::times(3, fn ($n) => $n * 2)->all())",
            "[2,4,6]",
        ),
        (
            "json_encode(collect([1, 2])->reduce(fn ($c, $n) => $c + $n, 10))",
            "13",
        ),
        ("json_encode(collect([1, 2])->avg())", "1.5"),
        // The keys of an array of PHP: one of each, and a number for a text that is one.
        (
            "json_encode(collect([['k' => 'a', 'v' => 1], ['k' => 'a', 'v' => 2]])->pluck('v', 'k')->all())",
            r#"{"a":2}"#,
        ),
        (
            "json_encode(collect([['k' => '7', 'v' => 1]])->keyBy('k')->has(7))",
            "true",
        ),
        (
            "json_encode(collect(['a', 'b', 'a'])->flip()->all())",
            r#"{"a":2,"b":1}"#,
        ),
        (
            "json_encode(collect([['on' => true], ['on' => false], ['on' => true]])->groupBy('on')->map(fn ($g) => count($g))->all())",
            r#"{"1":2,"0":1}"#,
        ),
        (
            "json_encode(collect([5 => 'a', 'k' => 'b'])->merge(['k' => 'c', 9 => 'd'])->all())",
            r#"{"0":"a","k":"c","1":"d"}"#,
        ),
        (
            "json_encode(collect([['a' => 1], ['a' => 2, 'b' => 3], 4])->collapse()->all())",
            r#"{"a":2,"b":3}"#,
        ),
        (
            "json_encode(collect(['1e1', 10, null])->diff(['10'])->values()->all())",
            r#"["1e1",null]"#,
        ),
        (
            "json_encode(collect(['1e1', 10])->intersect(['10'])->values()->all())",
            "[10]",
        ),
        ("json_encode(collect(['x' => 1])->has(['x', 'y']))", "false"),
        // A condition of when() may be a function, and one that gives nothing leaves the collection.
        (
            "json_encode(collect([1])->when(fn ($c) => $c->count() > 1, fn ($c) => $c->push(2))->all())",
            "[1]",
        ),
        (
            "json_encode(collect([])->whenEmpty(function ($c) { $x = 1; })->all())",
            "[]",
        ),
    ] {
        let found = rust_backend::php(code, vec![]);
        assert_eq!(
            found.map_err(|error| format!("{code}: {error}")).unwrap(),
            text(expected),
            "{code}"
        );
    }
    let day = "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')";
    for (code, expected) in [
        (
            "->modify('+2 hours')->toDateTimeString()",
            "2026-01-31 12:20:30",
        ),
        ("->sub('3 days')->toDateTimeString()", "2026-01-28 10:20:30"),
        (
            "->add('hour', 2)->toDateTimeString()",
            "2026-01-31 12:20:30",
        ),
        (
            "->addMonthNoOverflow()->toDateTimeString()",
            "2026-02-28 10:20:30",
        ),
        ("->addMilliseconds(250)->format('H:i:s.v')", "10:20:30.250"),
        (
            "->addMilliseconds(250)->addSeconds(2)->toJSON()",
            "2026-01-31T10:20:32.250000Z",
        ),
        (
            "->addMilliseconds(250)->toDateTimeString()",
            "2026-01-31 10:20:30",
        ),
        ("->toISOString()", "2026-01-31T10:20:30.000000Z"),
        ("->toRfc7231String()", "Sat, 31 Jan 2026 10:20:30 GMT"),
        ("->toRfc2822String()", "Sat, 31 Jan 2026 10:20:30 +0000"),
        ("->startOfWeek()->toDateTimeString()", "2026-01-26 00:00:00"),
        ("->endOfMonth()->toDateTimeString()", "2026-01-31 23:59:59"),
        ("->startOfQuarter()->toDateString()", "2026-01-01"),
        ("->setDate(2026, 14, 1)->toDateString()", "2027-02-01"),
    ] {
        let code = format!("{day}{code}");
        let found = rust_backend::php(&code, vec![]);
        assert_eq!(
            found.map_err(|error| format!("{code}: {error}")).unwrap(),
            text(expected),
            "{code}"
        );
    }
    let minutes = rust_backend::php(
        &format!("{day}->diffInMinutes('2026-01-31 10:22:00')"),
        vec![],
    );
    assert_eq!(minutes.unwrap(), Float(1.5));
}

/// Whether the evaluator said that the step needs PHP: neither what PHP throws nor a failed assertion.
fn needs_php(error: &Box<dyn std::error::Error>) -> bool {
    !error.is::<ServiceException>() && !error.is::<rust_backend::Failed>()
}

/// What PHP 8.4 with the Laravel of php/vendor gave for each, written as JSON, and None where the evaluator has to say
/// that it needs PHP: a wrong answer would pass or fail a test for nothing.
#[test]
fn laravel_answers_as_recorded() {
    let wrong: Vec<String> = RECORDED
        .iter()
        .filter_map(|(code, expected)| {
            let given = rust_backend::php(&format!("json_encode({code})"), vec![]);
            let right = match (&given, expected) {
                (Ok(given), Some(expected)) => *given == text(expected),
                (Err(error), None) => needs_php(error),
                _ => false,
            };
            (!right).then(|| format!("{code}: {expected:?}, not {given:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const RECORDED: &[(&str, Option<&str>)] = &[
    // A property whose name is in a variable.
    (
        "(function () { $o = (object) ['a' => 0, 'b' => 0]; foreach (['a' => 1, 'b' => [2]] as $k => $v) { $o->{$k} = $v; } $n = 'b'; $o->{$n}[] = 3; return [$o->a, $o->b]; })()",
        Some(r#"[1,[2,3]]"#),
    ),
    // What array_walk() leaves in the array, by a function that takes the item by reference or by its value.
    (
        "(function ($a) { $r = array_walk($a, function (&$v, $k, $by) { $v = $v.$k.$by; }, '!'); return [$r, $a]; })(['x' => 'a', 'y' => 'b'])",
        Some(r#"[true,{"x":"ax!","y":"by!"}]"#),
    ),
    (
        "(function ($a) { array_walk($a, function ($v) { $v = 0; }); return $a; })([1, 2])",
        Some(r#"[1,2]"#),
    ),
    (
        "(function ($a) { array_walk($a, fn (&$v) => $v++); return $a; })([[1], 2][0])",
        Some(r#"[2]"#),
    ),
    (
        "(function ($a) { $map = ['@o' => 7]; array_walk_recursive($a, function (mixed &$v) use ($map): void { if (is_string($v) && array_key_exists($v, $map)) { $v = $map[$v]; } }); return $a; })(['id' => '@o', 'in' => ['ids' => ['@o', '@n', []]]])",
        Some(r#"{"id":7,"in":{"ids":[7,"@n",[]]}}"#),
    ),
    (
        "(function ($a) { $seen = []; array_walk_recursive($a, function ($v, $k) use (&$seen) { $seen[] = $k.$v; }); return $seen; })(['a' => 1, 'b' => ['c' => 2, 'd' => [3]]])",
        Some(r#"["a1","c2","03"]"#),
    ),
    (
        "(function ($a) { array_walk($a, function (array &$v) { $v['n'] = count($v); }); return $a; })([['p' => 1], []])",
        Some(r#"[{"p":1,"n":1},{"n":0}]"#),
    ),
    (
        "[collect(['10', '9.5', 2])->sum(), collect([['total' => '1.10'], ['total' => null]])->sum('total'), array_sum(['10', '9']), collect(['1', '2'])->avg()]",
        Some(r#"[21.5,1.1,19,1.5]"#),
    ),
    (
        "[isset(['a' => 1]['a']['b']), ['a' => 1]['a']['b'] ?? 'none']",
        Some(r#"[false,"none"]"#),
    ),
    // PHP throws for a collection that a number is compared with.
    (
        "collect([1, 2])->chunk(1)->push(1.5)->sort(fn ($a, $b) => $b <=> $a)->values()",
        None,
    ),
    (
        "collect([1, 2])->chunk(2)->diffAssoc(['a' => 1])->reject(-1)",
        None,
    ),
    (
        "[\\Carbon\\Carbon::parse('2026-03-31')->isValid(), \\Carbon\\Carbon::parse('2026-03-31 10:00', 'Europe/Madrid')->isValid()]",
        Some("[true,true]"),
    ),
    // The second of a time before 1970, and what is no collection among collections.
    (
        "\\Carbon\\Carbon::parse('1960-01-01 00:00:00.5')->timestamp",
        Some(r#"-315619200"#),
    ),
    (
        "collect([1])->zip([5])->put('z', null)->filter()->count()",
        Some(r#"1"#),
    ),
    (
        "collect(['a' => ['id' => 1], 'b' => ['id' => 2]])->groupBy('id')->transform(fn ($all) => gettype($all))",
        None,
    ),
    (
        "collect([1, 2])->chunk(1)->put('z', 1)->doesntContain(1)",
        None,
    ),
    // What Laravel does in a few words of PHP, which the evaluator reads.
    (
        "[str('fooBar baz')->snake(), str('foo_bar')->studly(), str('foo-bar')->camel(), str('HelloWorld')->kebab(), str('emailVerifiedAt')->headline(), str(\"o'neil mc-gee\")->title()]",
        Some(
            r#"["foo_bar_baz","FooBar","fooBar","hello-world","Email Verified At","O'neil Mc-Gee"]"#,
        ),
    ),
    (
        "[\\Illuminate\\Support\\Str::mask('4242424242424242', '*', 0, -4), \\Illuminate\\Support\\Str::mask('ana@example.com', '*', -8, 3), \\Illuminate\\Support\\Str::initials('Ana Bo')]",
        Some(r#"["************4242","ana@exa***e.com","AB"]"#),
    ),
    (
        "[\\Illuminate\\Support\\Str::plural('category'), \\Illuminate\\Support\\Str::plural('Child'), \\Illuminate\\Support\\Str::plural('item', 1), \\Illuminate\\Support\\Str::singular('POLICIES')]",
        Some(r#"["categories","Children","item","POLICY"]"#),
    ),
    ("\\Illuminate\\Support\\Str::plural('children')", None),
    (
        "[str('a-b-c')->replaceFirst('-', '+'), str('a-b-c')->replaceLast('-', '+'), str('a1b22')->replaceMatches('/\\d+/', fn ($found) => \"[$found[0]]\"), str('a?b?')->replaceArray('?', [1, 2])]",
        Some(r#"["a+b-c","a-b+c","a[1]b[22]","a1b2"]"#),
    ),
    (
        "[str('[a] b')->between('[', ']'), str('a, b, c')->matchAll('/\\w/'), str('id: 5')->match('/\\d/'), str('a b c')->words(2), str('ab')->charAt(5)]",
        Some(r#"["a",["a","b","c"],"5","a b...",false]"#),
    ),
    (
        "\\Illuminate\\Support\\Str::doesntContain('abc', 'b', false, 'more than the function takes')",
        None,
    ),
    (
        "[\\Illuminate\\Support\\Arr::add(['a' => 1], 'b.c', 2), \\Illuminate\\Support\\Arr::prepend([1], 0), \\Illuminate\\Support\\Arr::join(['a', 'b', 'c'], ', ', ' and '), \\Illuminate\\Support\\Arr::partition([1, 2], fn ($n) => $n > 1)]",
        Some(r#"[{"a":1,"b":{"c":2}},[0,1],"a, b and c",[{"1":2},[1]]]"#),
    ),
    (
        "[collect([1, 2, 3])->sliding(2), collect(['a', 'b'])->zip([1]), collect([1, 2, 3])->split(2), collect([1, 1, 2])->duplicates(), collect([3, 1, 2])->median(), collect(['a', 'b', 'c'])->join(', ', ' and ')]",
        Some(r#"[[[1,2],{"1":2,"2":3}],[["a",1],["b",null]],[[1,2],[3]],{"1":1},2,"a, b and c"]"#),
    ),
    (
        "[\\Carbon\\Carbon::parse('2026-01-31')->month(2), \\Carbon\\Carbon::parse('2026-01-30')->addWeekdays(3), \\Carbon\\Carbon::parse('2026-01-31')->next('friday'), \\Carbon\\Carbon::parse('2026-01-31 10:00')->modify('last day of next month')]",
        Some(
            r#"["2026-03-03T00:00:00.000000Z","2026-02-04T00:00:00.000000Z","2026-02-06T00:00:00.000000Z","2026-02-28T10:00:00.000000Z"]"#,
        ),
    ),
    (
        "(function () { $d = \\Carbon\\Carbon::parse('2026-01-31 10:20:30'); $d->day(1); return $d->toDateTimeString(); })()",
        Some(r#""2026-01-01 10:20:30""#),
    ),
    (
        "[\\Carbon\\Carbon::createFromFormat('!d/m/Y H:i', '03/02/2026 10:05'), \\Carbon\\Carbon::createFromFormat('!Y-m-d', '2026-02-03'), \\Carbon\\Carbon::create(2026, 2, 3, 4)]",
        Some(
            r#"["2026-02-03T10:05:00.000000Z","2026-02-03T00:00:00.000000Z","2026-02-03T04:00:00.000000Z"]"#,
        ),
    ),
    (
        "\\Carbon\\Carbon::createFromFormat('!Y-m-d', '2026-02-31')",
        None,
    ),
    (
        "[\\Carbon\\Carbon::parse('2026-01-31')->diffInMonths('2026-03-15'), \\Carbon\\Carbon::parse('2024-02-29')->diffInYears('2026-03-01'), \\Carbon\\Carbon::parse('2026-01-02')->dayName]",
        Some(r#"[1.4285714285714286,2,"Friday"]"#),
    ),
    (
        "[\\Carbon\\Carbon::parse('2026-01-02')->diffForHumans('2026-01-01'), \\Carbon\\Carbon::parse('2025-01-02')->diffForHumans('2026-02-01'), \\Carbon\\Carbon::parse('2026-01-02')->diffForHumans('2026-01-20')]",
        Some(r#"["1 day after","1 year before","2 weeks before"]"#),
    ),
    (
        "json_encode(['at' => \\Carbon\\Carbon::parse('2026-07-12'), 'in' => [\\Carbon\\Carbon::parse('2026-07-12')->endOfDay()]])",
        Some(
            r#""{\"at\":\"2026-07-12T00:00:00.000000Z\",\"in\":[\"2026-07-12T23:59:59.999999Z\"]}""#,
        ),
    ),
    // An operator reads the number of a text, and what is none throws.
    (
        "['5' + '1.5', '10' * 2, '10' > 9, null + 1, '7' % 4]",
        Some(r#"[6.5,20,true,1,3]"#),
    ),
    ("'abc' * 1", None),
    // The numbers add up in their order.
    (
        "collect([10, 9, 2, 33, 9.99, 3])->sum()",
        Some(r#"66.99000000000001"#),
    ),
    (
        "collect(['B', 1, true, 'A', 2, false])->sort(fn ($a, $b) => $b <=> $a)->values()",
        None,
    ),
    // An error within a write is no array that starts here.
    (
        "collect(['a' => ['b' => 1], 'd' => []])->unless(false, fn ($c) => $c->push(1))->uniqueStrict()",
        None,
    ),
    // The slash at the end is no name.
    (
        "[class_basename('a/b/'), class_basename('App\\\\Models\\\\User')]",
        Some(r#"["b","User"]"#),
    ),
    // From PHP 8.4 on it rounds beyond 15 digits too.
    ("round(508052625829.39606, 4)", None),
    // The end of a unit has its microseconds in a list, in what a function returns and after other methods.
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->endOfDay()->jsonSerialize()",
        Some(r#""2026-01-31T23:59:59.999999Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->max(\\Carbon\\Carbon::parse('2024-02-29'))",
        Some(r#""2026-01-31T00:00:00.000000Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->max(\\Carbon\\Carbon::parse('2024-02-29')) instanceof \\Carbon\\CarbonInterface",
        Some(r#"true"#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->addYears(30000)->year",
        None,
    ),
    // What PHP warns of, Laravel throws.
    ("['a' => 1]['b']", None),
    ("is_null(collect(['a' => 1])['b'])", None),
    (
        "[null ?? ['a' => 1]['b'] ?? 5, null ?? ['a' => 1]['a'] ?? 5, ['a' => 1]['c'] ?? ['a' => 1]['b'] ?? null]",
        Some("[5,1,null]"),
    ),
    (
        "[['a' => 1]['b'] ?? 5, isset(['a' => 1]['b']), empty(['a' => 1]['b'])]",
        Some(r#"[5,false,true]"#),
    ),
    ("collect([1, 2])->diff([[1], [2]])", None),
    ("collect([1, 2])->intersect([[1], [2]])", None),
    ("array_unique([1, [1]])", None),
    // isset() of what the evaluator can't tell.
    ("isset(collect([1])->unknown()['a'])", None),
    // What a function of Str leaves as it was keeps its type.
    (
        "[\\Illuminate\\Support\\Str::limit(5), \\Illuminate\\Support\\Str::limit(12345, 2), \\Illuminate\\Support\\Str::afterLast(null, '/'), \\Illuminate\\Support\\Str::before(false, '/')]",
        Some(r#"[5,"12...",null,false]"#),
    ),
    (
        "(function () { parse_str('1=a&x[2]=3&x[]=4&y[]=1&y[5]=2&y[]=3', $o); return $o; })()",
        Some(r#"{"1":"a","x":{"2":"3","3":"4"},"y":{"0":"1","5":"2","6":"3"}}"#),
    ),
    (
        "(function () { try { throw new \\RuntimeException('no', '5'); } catch (\\RuntimeException $e) { return $e->getCode(); } })()",
        None,
    ),
    // A collection of collections: each is an object, and true.
    (
        "collect([1, 2, 3])->chunk(2)->map(fn ($part) => [gettype($part), is_array($part), (bool) $part])",
        Some(r#"[["object",false,true],["object",false,true]]"#),
    ),
    (
        "collect([1, 2])->partition(fn ($n) => $n > 0)->filter()->count()",
        Some(r#"2"#),
    ),
    ("collect([1, 2])->chunk(1)->contains(1)", None),
    (
        "(function () { $c = collect([1, 2, 3])->intersect([1]); $c->push(4); return $c; })()",
        None,
    ),
    // The text goes after the pattern, and the result of pipe() is another Stringable.
    (
        "[str('abc')->pipe(fn ($text) => $text->length())->append('!')]",
        Some(r#"["3!"]"#),
    ),
    // A method that changes the collection of a variable. Another that has the same one needs PHP.
    (
        "(function () { $c = collect([1]); $c->push(2); $c->push(3)->push(4); return $c; })()",
        Some(r#"[1,2,3,4]"#),
    ),
    (
        "(function () { $c = collect(['a' => 1]); $c->put('b', 2); $c['c'] = 3; $c->forget('a'); return [$c, $c->count()]; })()",
        Some(r#"[{"b":2,"c":3},2]"#),
    ),
    (
        "(function () { $c = collect([1, 2, 3]); return [$c->pop(), $c->shift(), $c]; })()",
        Some(r#"[3,1,[2]]"#),
    ),
    (
        "(function () { $c = collect([1, 2, 3, 4]); $d = $c->splice(1, 2); $c->transform(fn ($n) => $n * 2); return [$c, $d]; })()",
        Some(r#"[[2,8],[2,3]]"#),
    ),
    (
        "(function () { $c = collect([1, 2]); $c->prepend(0); $c->prepend('z', 'k'); $c->unshift(5); return $c; })()",
        Some(r#"{"0":5,"k":"z","1":0,"2":1,"3":2}"#),
    ),
    (
        "(function () { $c = collect(); foreach ([1, 2] as $n) { $c->push($n); } $d = $c->map(fn ($n) => $n); $d->push(3); return [$c, $d]; })()",
        Some(r#"[[1,2],[1,2,3]]"#),
    ),
    (
        "(function () { $a = ['x' => collect([1])]; $a['x']->push(2); return $a; })()",
        Some(r#"{"x":[1,2]}"#),
    ),
    (
        "(function () { $c = collect([1, 2]); $c->forget(1); $c->push(3); return $c; })()",
        None,
    ),
    (
        "(function () { $c = collect([1]); $d = $c; $c->push(2); return $d; })()",
        None,
    ),
    (
        "(function () { $c = collect(); collect([1, 2])->each(fn ($n) => $c->push($n)); return $c; })()",
        None,
    ),
    (
        "(function () { $c = collect([1]); $count = fn () => $c->count(); $c->push(2); return $count(); })()",
        None,
    ),
    ("tap(collect([1]), fn ($c) => $c->push(2))", None),
    (
        "[collect([1, 2, 3])->pop(2), collect([1, 2, 3])->shift(2), collect(['a' => 1])->pull('b', fn () => 7)]",
        Some(r#"[[3,2],[1,2],7]"#),
    ),
    (
        "[collect(['a' => 1])->prepend(3, 'a'), collect([1])->put(null, 3)]",
        Some(r#"[{"a":3},[1,3]]"#),
    ),
    // An HtmlString is an object, whose text is not in its JSON.
    ("str('<b>')->toHtmlString()", Some("{}")),
    ("new \\Illuminate\\Support\\HtmlString('<b>')", Some("{}")),
    ("is_object(str('<b>')->toHtmlString())", Some("true")),
    ("str('<b>')->toHtmlString()->toHtml()", Some(r#""<b>""#)),
    ("str('<b>')->toHtmlString().'!'", Some(r#""<b>!""#)),
    ("str('<b>')->toHtmlString() == '<b>'", Some("true")),
    (
        "str('<b>')->toHtmlString() instanceof \\Illuminate\\Contracts\\Support\\Htmlable",
        Some("true"),
    ),
    (
        "[e(str('&')->toHtmlString()), e(str('&'))]",
        Some(r#"["&","&amp;"]"#),
    ),
    // The type of a parameter: an integer is a float for one, and other values depend on strict_types.
    ("is_float((fn (float $a) => $a)(2))", Some("true")),
    ("(fn (?int $a) => $a)(null)", Some("null")),
    ("(fn (int|string $a) => $a)('9')", Some(r#""9""#)),
    ("(fn (int $a = null) => $a)(null)", Some("null")),
    ("(fn (int $a) => $a)('9')", Some("9")),
    ("(fn (string $a) => $a)(9)", Some(r#""9""#)),
    ("(fn (string ...$a) => $a)(9)", Some(r#"["9"]"#)),
    // An array with names, spread into the arguments of a call.
    (
        "(fn (...$a) => $a)(...[3 => 'x', 1 => 'y'])",
        Some(r#"["x","y"]"#),
    ),
    ("(fn (...$a) => $a)(...['b' => 1])", None),
    ("(fn ($a, $b) => $a)(...['b' => 1, 'a' => 2])", None),
    // collect() of one value is a list of it, and of null an empty one.
    ("collect('x')", Some(r#"["x"]"#)),
    ("collect(null)", Some("[]")),
    ("collect(0)->count()", Some("1")),
    ("collect(false)->all()", Some("[false]")),
    ("collect([1])", Some("[1]")),
    // flatMap() merges the arrays: the names stay and the last of each wins.
    (
        "collect(['a' => 1, 'b' => 2])->flatMap(fn ($v, $k) => [$k => $v])",
        Some(r#"{"a":1,"b":2}"#),
    ),
    (
        "collect([['t' => ['x' => 1, 5]], ['t' => ['x' => 2, 6]]])->flatMap(fn ($r) => $r['t'])",
        Some(r#"{"x":2,"0":5,"1":6}"#),
    ),
    ("collect([1, 2])->flatMap(fn ($v) => $v)->all()", Some("[]")),
    (
        "collect([[1, 2], [3]])->flatMap(fn ($v) => collect($v))",
        Some("[1,2,3]"),
    ),
    // The order of values of several types is the one of PHP's <=>, and one that depends on where the sort starts needs PHP.
    ("collect([2, 'b'])->max()", Some(r#""b""#)),
    ("collect([1, []])->max()", Some("[]")),
    ("collect(['A', 'b', 1])->min()", Some("1")),
    ("collect([null, 3, false])->min()", Some("false")),
    (
        "collect([['t' => []]])->every('t', '<', '10')",
        Some("false"),
    ),
    (
        "collect([['n' => 'Ann']])->where('n', '>', 1)",
        Some(r#"[{"n":"Ann"}]"#),
    ),
    (
        "collect([['n' => null], ['n' => 'b']])->where('n', '<=', 'a')",
        Some(r#"[{"n":null}]"#),
    ),
    (
        "collect([['n' => 'b'], ['n' => null], ['n' => 'a']])->sortBy('n')->pluck('n')",
        Some(r#"[null,"a","b"]"#),
    ),
    (
        "collect([['n' => 2], ['n' => null], ['n' => 0]])->sortByDesc('n')->pluck('n')",
        None,
    ),
    (
        "collect(['b' => 1, 'a' => 2, 10 => 3])->sortKeys()",
        Some(r#"{"10":3,"a":2,"b":1}"#),
    ),
    (
        "collect(['b' => 1, 'a' => 2])->sortKeysDesc()",
        Some(r#"{"b":1,"a":2}"#),
    ),
    (
        "collect([1 => 'x', 3 => 'z', 2 => 'y'])->sortKeysDesc()",
        Some(r#"{"3":"z","2":"y","1":"x"}"#),
    ),
    (
        "collect([true, null, false])->sort()->values()",
        Some("[null,false,true]"),
    ),
    (
        "collect([['n' => 'b'], ['n' => 3], ['n' => '20']])->sortBy('n')",
        None,
    ),
    // The keys that a collection and Arr read: "1" and true are 1, and null is no key for only() and except().
    ("collect(['a', 'b'])->only(null)", Some(r#"["a","b"]"#)),
    ("collect(['a', 'b'])->except(null)", Some(r#"["a","b"]"#)),
    ("collect(['x', 'y'])->hasAny('1')", Some("true")),
    ("collect(['x', 'y'])->hasAny(true)", Some("true")),
    ("collect(['x', 'y'])->has('1', 0)", Some("true")),
    ("collect(['x', 'y'])->has('1', 7)", Some("false")),
    (
        "collect(['a' => ['b' => 1, 'c' => 2]])->except('a.b')",
        Some(r#"{"a":{"c":2}}"#),
    ),
    (
        "collect(['a' => 1, 'b' => 2])->only(['b', 'z'])",
        Some(r#"{"b":2}"#),
    ),
    (
        "\\Illuminate\\Support\\Arr::has(['' => 1], null)",
        Some("false"),
    ),
    ("collect(['a', 'b'])->flip()", Some(r#"{"a":0,"b":1}"#)),
    ("collect([1.5, true])->flip()", None),
    ("\\Illuminate\\Support\\Arr::only(['b', 'A'], true)", None),
    (
        "\\Illuminate\\Support\\Arr::except([10, '0'], ['1', false])",
        None,
    ),
    // Without a path, the whole array; a value that is there and null is no default.
    (
        "\\Illuminate\\Support\\Arr::get(['a' => ['*' => 'literal', 'x' => 'other']], 'a.*')",
        Some(r#""literal""#),
    ),
    (
        "\\Illuminate\\Support\\Arr::get(['a' => ['x' => 'other']], 'a.*', 'd')",
        Some(r#""d""#),
    ),
    (
        "\\Illuminate\\Support\\Arr::get(['a' => 1], null, 'd')",
        Some(r#"{"a":1}"#),
    ),
    ("data_get(['a' => 1], null, 'd')", Some(r#"{"a":1}"#)),
    // The spaces of trim(), not those of Unicode.
    (
        "[blank(\"\\u{a0}\"), blank(\"\\u{3000}\"), filled(\"\\f\"), blank(\" \\0\\v\\n\"), blank(\"\\xff\")]",
        Some("[false,false,true,true,false]"),
    ),
    (
        "collect([['role' => 'a', 'team' => 1], ['role' => 'b', 'team' => 2], ['role' => 'a', 'team' => 2]])->groupBy(['role', 'team'], true)",
        Some(
            r#"{"a":{"1":[{"role":"a","team":1}],"2":{"2":{"role":"a","team":2}}},"b":{"2":{"1":{"role":"b","team":2}}}}"#,
        ),
    ),
    (
        "collect([['role' => 'a', 'team' => 1], ['role' => 'b', 'team' => 2], ['role' => 'a', 'team' => 2]])->groupBy(['role', fn ($row) => $row['team'] * 10])",
        Some(
            r#"{"a":{"10":[{"role":"a","team":1}],"20":[{"role":"a","team":2}]},"b":{"20":[{"role":"b","team":2}]}}"#,
        ),
    ),
    (
        "collect(['x' => ['in' => ['a', 'b']], 'y' => ['in' => ['b']]])->groupBy('in', preserveKeys: true)",
        Some(r#"{"a":{"x":{"in":["a","b"]}},"b":{"x":{"in":["a","b"]},"y":{"in":["b"]}}}"#),
    ),
    // A search asks no more than it needs.
    (
        "(function () { $seen = []; $is = function ($n) use (&$seen) { $seen[] = $n; return $n === 2; }; $all = collect([1, 2, 3]); return [$all->first($is), $all->last($is), $all->contains($is), $all->doesntContain($is), $all->every($is), $all->firstOrFail($is), $all->search($is), $seen]; })()",
        Some("[2,2,true,false,false,2,1,[1,2,3,2,1,2,1,2,1,1,2,1,2]]"),
    ),
    (
        "[collect([1, 0])->first(fn ($n) => 1 / $n > 0), collect([null])->firstOrFail(fn ($n) => $n === null)]",
        Some("[1,null]"),
    ),
    // An interface of Laravel may extend another one.
    (
        "(new class implements \\Illuminate\\Contracts\\Queue\\ShouldQueueAfterCommit {}) instanceof \\Illuminate\\Contracts\\Queue\\ShouldQueue",
        None,
    ),
    ("data_get('x', null, 'd')", Some(r#""x""#)),
    ("data_get(['a' => null], 'a', 'd')", Some("null")),
    ("data_get(['a' => ['b' => null]], 'a.b', 'd')", Some("null")),
    ("data_get(['a' => 1], 'b', 'd')", Some(r#""d""#)),
    (
        "data_get(['a' => 1], 'b', fn () => 'made')",
        Some(r#""made""#),
    ),
    ("data_get(['a' => 1], 'a.b', 'd')", Some(r#""d""#)),
    ("data_get('x', '*', 'd')", Some(r#""d""#)),
    (
        "(function () { $a = 'x'; data_fill($a, 'c', 1); return $a; })()",
        Some("[]"),
    ),
    (
        "(function () { try { \\Illuminate\\Support\\Arr::string(['a' => 1], null, 'd'); } catch (\\InvalidArgumentException $e) { return $e->getMessage(); } })()",
        Some(r#""Array value for key [] must be a string, array found.""#),
    ),
    // data_fill() and data_set() of what is no array, or of null.
    (
        "(function () { $a = 'x'; data_fill($a, 'c', 1); return $a; })()",
        Some("[]"),
    ),
    (
        "(function () { $a = null; data_fill($a, 'a.b', 1); return $a; })()",
        Some(r#"{"a":[]}"#),
    ),
    (
        "(function () { $a = []; data_fill($a, 'a.b', 1); return $a; })()",
        Some(r#"{"a":{"b":1}}"#),
    ),
    (
        "(function () { $a = [null, 2]; data_fill($a, '*', 1); return $a; })()",
        Some("[null,2]"),
    ),
    (
        "(function () { $a = ['a' => 5]; data_set($a, 'a.b', 1); return $a; })()",
        Some(r#"{"a":{"b":1}}"#),
    ),
    (
        "(function () { $a = [['b' => null], []]; data_fill($a, '*.b', 1); return $a; })()",
        Some(r#"[{"b":null},{"b":1}]"#),
    ),
    (
        "(function () { $a = ['a' => ['b' => 1, 'c' => 2], 'd' => 3]; data_forget($a, 'a.b'); data_forget($a, 'd.e'); data_forget($a, 'x.y'); return $a; })()",
        Some(r#"{"a":{"c":2},"d":3}"#),
    ),
    (
        "(function () { $a = [['b' => 1, 'c' => 2], ['b' => 3], 4]; data_forget($a, '*.b'); data_forget($a, '*'); return $a; })()",
        Some(r#"[{"c":2},[],4]"#),
    ),
    // max(), min() and avg() give a function the item alone, and filter() takes no path.
    ("collect([null, 1, 3])->max(fn ($v) => $v ?? 9)", Some("3")),
    ("collect([null, 1, 3])->min(fn ($v) => $v ?? 0)", Some("0")),
    ("collect([null, 1, 3])->avg(fn ($v) => $v ?? 5)", Some("3")),
    ("collect([1, 3])->max(fn ($v, $k) => $k)", None),
    ("collect([1, 3])->avg(fn ($v, $k) => $k)", None),
    ("collect([['id' => 1]])->filter('id')", None),
    // forPage() starts at the first item for a page before it, and goes back with a negative size.
    ("collect([1, 2, 3])->forPage(-1, 2)", Some("[1,2]")),
    ("collect([1, 2, 3])->forPage(3, -1)", Some("[1,2]")),
    ("collect([1, 2, 3, 4])->forPage(-1, -2)", Some("[]")),
    ("collect([1, 2, 3])->forPage(2, 2)", Some(r#"{"2":3}"#)),
    // unique() of values of several types depends on the order that PHP sorts them in.
    (
        "collect([1, '1', 2, 'a', 'a'])->unique()",
        Some(r#"{"0":1,"2":2,"3":"a"}"#),
    ),
    (
        "collect([['a' => 1], ['a' => 1], ['a' => 2]])->unique()",
        Some(r#"{"0":{"a":1},"2":{"a":2}}"#),
    ),
    (
        "collect([3, null, 'x', 3])->unique()",
        Some(r#"[3,null,"x"]"#),
    ),
    ("collect(['a', '0', false, '9', null])->unique()", None),
    // A `?->` of null leaves the rest of its chain, with the arguments.
    (
        "(function () { $a = null; return [$a?->b()->c()->d, $a?->b->c['d']->e(), $a?->each(fn ($one) => $one)->all()]; })()",
        Some("[null,null,null]"),
    ),
    (
        "(function () { $a = null; $b = new \\Tests\\Support\\Basket('mine'); $a?->first()->second($b->add('a')); return $b->shown(); })()",
        Some(r#""mine:""#),
    ),
    (
        "(function () { $b = new \\Tests\\Support\\Basket('mine'); return $b?->add('a')->shown(); })()",
        Some(r#""mine:a""#),
    ),
    // PHP's own dates.
    (
        "(new \\DateTime('2026-01-31 10:20:30', new \\DateTimeZone('Asia/Tokyo')))->getTimestamp()",
        Some("1769822430"),
    ),
    // A date of Carbon changes with its methods, and one of CarbonImmutable gives another.
    (
        "(function () { $a = \\Carbon\\CarbonImmutable::parse('2026-01-31'); $b = $a->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-01-312026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31')->toImmutable(); $b = $a; $b->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a->copy()->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-01-312026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $a = $a->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $a->startOfDay(); return $a->toDateString(); })()",
        Some(r#""2026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(function () { $a = \\Illuminate\\Support\\Facades\\Date::parse('2026-01-31'); $a->subDays(2); return $a->toDateString(); })()",
        Some(r#""2026-01-29""#),
    ),
    // The step of a loop, and several changes in one statement.
    (
        "(function () { $days = []; for ($day = \\Carbon\\Carbon::parse('2026-01-30'); $day->format('Y-m') === '2026-01'; $day->addDay()) { if ($day->isSaturday()) { $days[] = $day->toDateString(); } } return $days; })()",
        Some(r#"["2026-01-31"]"#),
    ),
    (
        "(function () { $day = \\Carbon\\Carbon::parse('2026-01-31 10:00:00'); $day->addDay()->startOfDay(); $day->subHour(); return $day->toDateTimeString(); })()",
        Some(r#""2026-01-31 23:00:00""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a; $b->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    // A collection is an object: true also when it is empty, and no array.
    ("is_array(collect([]))", Some("false")),
    ("is_object(collect([1]))", Some("true")),
    ("empty(collect([]))", Some("false")),
    ("!collect([])", Some("false")),
    ("collect([]) ? 1 : 0", Some("1")),
    ("collect([]) && true", Some("true")),
    (
        "(function () { $a = collect([]); return is_array($a) || !$a; })()",
        Some("false"),
    ),
    (
        "collect([1])->map(fn ($v) => $v) instanceof \\Illuminate\\Support\\Collection",
        Some("true"),
    ),
    ("is_array(collect([1])->all())", Some("true")),
    ("collect([1]) === [1]", Some("false")),
    ("collect([1]) == [1]", Some("false")),
    ("collect([]) ?: 'none'", Some("[]")),
    ("collect([1]) === collect([1])", None),
    // A date is an object too, whose JSON is another text; the end of a day has microseconds.
    (
        "is_string(\\Carbon\\Carbon::parse('2026-07-12'))",
        Some("false"),
    ),
    (
        "is_object(\\Carbon\\Carbon::parse('2026-07-12'))",
        Some("true"),
    ),
    (
        "json_encode(\\Carbon\\Carbon::parse('2026-07-12 10:00:00'))",
        Some(r#""\"2026-07-12T10:00:00.000000Z\"""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12') === '2026-07-12 00:00:00'",
        Some("false"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12') instanceof \\DateTimeInterface",
        Some("true"),
    ),
    // A parameter that is a `string` has no date, until the function writes one in it.
    (
        "(function (string $day) { return $day instanceof \\DateTimeInterface; })('2026-07-12')",
        Some("false"),
    ),
    (
        "(function (string $day) { return (fn ($d) => $d instanceof \\DateTimeInterface)($day); })('2026-07-12')",
        Some("false"),
    ),
    (
        "(function (string $day) { $day = \\Carbon\\Carbon::parse($day); return $day instanceof \\DateTimeInterface; })('2026-07-12')",
        Some("true"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12')->endOfDay()->toJSON()",
        Some(r#""2026-07-12T23:59:59.999999Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12')->endOfMonth()->format('H:i:s.u')",
        Some(r#""23:59:59.999999""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12')->endOfDay()->toDateTimeString()",
        Some(r#""2026-07-12 23:59:59""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12')->diffInHours(\\Carbon\\Carbon::parse('2026-07-12')->endOfDay())",
        Some("23.99999999972222"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12')->endOfDay()->eq('2026-07-12 23:59:59')",
        Some("false"),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-07-12')->endOfDay(); return $a->gt('2026-07-12 23:59:59'); })()",
        Some("true"),
    ),
    (
        "json_encode(['at' => \\Carbon\\Carbon::parse('2026-07-12')])",
        Some(r#""{\"at\":\"2026-07-12T00:00:00.000000Z\"}""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-12') === \\Carbon\\Carbon::parse('2026-07-12')",
        None,
    ),
    // Carbon divides from one unit to the next, and each division rounds.
    (
        "\\Carbon\\Carbon::parse('2026-06-30 23:59:59.999999')->diffInHours('1999-12-31 23:59:59')",
        Some("-232272.00027777752"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-01')->diffInWeeks('2026-02-02 07:03:11')",
        Some("4.613411044973545"),
    ),
    // What a date does with an hour past the last one, two signs, half a millisecond and its fraction.
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->setTime(25, 61, 61)->toDateTimeString()",
        Some(r#""2026-02-01 02:02:01""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->setTime(-1, 0)->toDateTimeString()",
        Some(r#""2026-01-30 23:00:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->modify('+-7 hours')->toDateTimeString()",
        Some(r#""2026-01-31 03:20:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->modify('--2 days')->toDateTimeString()",
        Some(r#""2026-02-02 10:20:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-06-30 23:59:59.999999')->getTimestampMs()",
        Some("1782864000000"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-06-30 23:59:59.999999') . ''",
        Some(r#""2026-06-30 23:59:59""#),
    ),
    (
        "(string) \\Carbon\\Carbon::parse('2026-06-30 23:59:59.999999')",
        Some(r#""2026-06-30 23:59:59""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->toDateTimeString('minute')",
        None,
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 10:20:30')->timestampMs",
        None,
    ),
    (
        "\\Illuminate\\Support\\Str::slug('foo_bar baz', 'World')",
        None,
    ),
    // A date that says its offset is told there.
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->toDateTimeString()",
        Some(r#""2026-01-31 10:20:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->getTimestamp()",
        Some("1769847630"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->eq('2026-01-31 08:20:30')",
        Some("true"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->toJSON()",
        Some(r#""2026-01-31T08:20:30.000000Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30:00-0500')->toDateString()",
        Some(r#""2026-01-31""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30Z')->format('H:i')",
        Some(r#""10:20""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+00:00')->format('H:i')",
        Some(r#""10:20""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->utc()->format('H:i')",
        Some(r#""08:20""#),
    ),
    ("is_null(json_decode('{\"\\\\u0000a\":1}'))", Some("true")),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->format('H:i')",
        Some(r#""10:20""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31T10:20:30+02:00')->addDay()",
        None,
    ),
    // What the clocks of another timezone say, and back.
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->toDateString()",
        Some(r#""2026-08-01""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->toIso8601String()",
        Some(r#""2026-08-01T01:30:00+02:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->hour",
        Some("1"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->setTimezone('UTC')->format('d H:i')",
        Some(r#""31 23:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->format('T')",
        None,
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->setTimezone('Europe/Madrid')->startOfDay()->toIso8601String()",
        Some(r#""2026-08-01T00:00:00+02:00""#),
    ),
    (
        "(fn ($d) => [$d->copy()->startOfDay()->format('c'), $d->copy()->endOfDay()->format('Y-m-d H:i:s.uP'), $d->getTimezone()->getName()])(\\Carbon\\Carbon::parse('2026-03-29 12:00', 'Asia/Tokyo'))",
        Some(r#"["2026-03-29T00:00:00+09:00","2026-03-29 23:59:59.999999+09:00","Asia\/Tokyo"]"#),
    ),
    // The day that the clocks change: its first hour has another offset, or is one that doesn't exist.
    (
        "(fn ($d) => [$d->copy()->startOfDay()->format('c'), $d->copy()->endOfDay()->format('c')])(\\Carbon\\Carbon::parse('2026-03-29 12:00', 'Europe/Madrid'))",
        Some(r#"["2026-03-29T00:00:00+01:00","2026-03-29T23:59:59+02:00"]"#),
    ),
    (
        "(fn ($d) => $d->copy()->endOfDay()->toJSON())(\\Carbon\\Carbon::parse('2026-03-29 12:00', 'Asia/Tokyo'))",
        Some(r#""2026-03-29T14:59:59.999999Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2018-11-04 12:00', 'America/Sao_Paulo')->startOfDay()->format('c')",
        Some(r#""2018-11-04T01:00:00-02:00""#),
    ),
    // A text with an offset has it for a timezone.
    (
        "(fn ($d) => [$d->startOfDay()->format('c'), $d->getTimezone()->getName()])(\\Carbon\\Carbon::parse('2026-03-31T10:00:00+0900'))",
        Some(r#"["2026-03-31T00:00:00+09:00","+09:00"]"#),
    ),
    // Two timezones with one text: which one it is can't be told.
    (
        "[\\Carbon\\Carbon::parse('2026-07-01', 'Europe/Madrid'), \\Carbon\\Carbon::parse('2026-07-01', 'Europe/Paris')->startOfDay()]",
        None,
    ),
    (
        "(new \\DateTimeImmutable('2026-01-31', new \\DateTimeZone('Asia/Tokyo')))->getTimezone()->getName()",
        Some(r#""Asia\/Tokyo""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-07-31 23:30')->getTimezone()->getName()",
        Some(r#""UTC""#),
    ),
    // PHP's own dates are objects.
    (
        "(new \\DateTimeImmutable('2026-01-31 +10 days'))->format('Y-m-d H:i')",
        Some(r#""2026-02-10 00:00""#),
    ),
    (
        "(new \\DateTime('2026-07-31 23:30', new \\DateTimeZone('Europe/Madrid')))->format('c')",
        Some(r#""2026-07-31T23:30:00+02:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse(new \\DateTime('2026-01-31'))->addDay()->toDateString()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(fn ($date) => [$date->modify('+1 day')->format('d'), $date->format('d')])(new \\DateTime('2026-01-30'))",
        Some(r#"["31","31"]"#),
    ),
    (
        "(fn ($date) => [$date->modify('+1 day')->format('d'), $date->format('d')])(new \\DateTimeImmutable('2026-01-30'))",
        Some(r#"["31","30"]"#),
    ),
    (
        "(new \\DateTime('2026-01-31')) instanceof \\DateTimeInterface",
        Some("true"),
    ),
    ("new \\DateTime('tomorrow')", None),
    // The hour that the clocks repeat is the second one in Madrid and the first one in New York.
    (
        "\\Carbon\\Carbon::parse('2026-10-25 02:30', 'Europe/Madrid')->utc()->format('H:i')",
        Some(r#""01:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-10-25 02:30', 'Europe/Madrid')->getTimestamp()",
        Some("1792891800"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-11-01 01:30', 'America/New_York')->utc()->format('H:i')",
        Some(r#""05:30""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-10-25 01:30', 'Europe/London')->getTimestamp()",
        Some("1792891800"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-03-29 02:30', 'Europe/Madrid')->getTimestamp()",
        Some("1774747800"),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-10-28 02:30:01.5', 'Europe/Madrid')->utc()",
        None,
    ),
    (
        "\\Carbon\\Carbon::parse('2026-10-28 02:30', 'Europe/Madrid') < \\Carbon\\Carbon::parse('2026-10-28 02:00')",
        None,
    ),
    // The same moment in another timezone: what it says of itself is of there, and what moves it isn't known here.
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30')->setTimezone('Asia/Tokyo')->toDateTimeString()",
        Some(r#""2026-02-01 08:30:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30')->tz('Asia/Tokyo')->toIso8601String()",
        Some(r#""2026-02-01T08:30:00+09:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30')->timezone('Asia/Tokyo')->isSunday()",
        Some(r#"true"#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30')->setTimezone('Asia/Tokyo')->day",
        Some(r#"1"#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30', 'America/New_York')->day",
        Some(r#"31"#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30', 'America/New_York')->setTimezone('UTC')->toDateTimeString()",
        Some(r#""2026-02-01 04:30:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31 23:30')->setTimezone('Asia/Tokyo')->toJSON()",
        Some(r#""2026-01-31T23:30:00.000000Z""#),
    ),
    (
        "'at '.\\Carbon\\Carbon::parse('2026-01-31')->setTimezone('Asia/Tokyo')",
        Some(r#""at 2026-01-31 09:00:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->endOfDay()->tz('UTC')->toJSON()",
        Some(r#""2026-01-31T23:59:59.999999Z""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->endOfDay()->tz('Asia/Tokyo')->toJSON()",
        None,
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->setTimezone('Asia/Tokyo')->format('T')",
        None,
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->setTimezone('Asia/Tokyo')->startOfDay()->utc()->toDateTimeString()",
        Some(r#""2026-01-30 15:00:00""#),
    ),
    (
        "\\Carbon\\Carbon::parse('2026-01-31')->parse('2026-08-10 12:00')->toDateTimeString()",
        Some(r#""2026-08-10 12:00:00""#),
    ),
    // The other ways that array_unique() compares.
    (
        "array_unique([1, '1', 2, 2.0, 'a', 'A'], SORT_REGULAR)",
        Some(r#"{"0":1,"2":2,"4":"a","5":"A"}"#),
    ),
    (
        "array_unique([[1], [1], [2]], SORT_REGULAR)",
        Some(r#"{"0":[1],"2":[2]}"#),
    ),
    (
        "array_unique(['10', 10, '1e1', 'x'], SORT_NUMERIC)",
        Some(r#"{"0":"10","3":"x"}"#),
    ),
    (
        "array_unique([3, '3', 'b', 'b'], SORT_STRING)",
        Some(r#"{"0":3,"2":"b"}"#),
    ),
    (
        "bin2hex(mb_convert_encoding('PEÑA € 日', 'ISO-8859-1', 'UTF-8'))",
        Some(r#""5045d141203f203f""#),
    ),
    (
        "bin2hex(mb_convert_encoding('Ñ €', 'Windows-1252', 'UTF-8'))",
        Some(r#""d12080""#),
    ),
    (
        "bin2hex(mb_convert_encoding('ñ', 'UTF-16LE'))",
        Some(r#""f100""#),
    ),
    (
        "bin2hex(mb_convert_encoding(hex2bin('61f16f80'), 'UTF-8', 'Windows-1252'))",
        Some(r#""61c3b16fe282ac""#),
    ),
    (
        "mb_convert_encoding(hex2bin('ff'), 'ISO-8859-1', 'UTF-8')",
        None,
    ),
    ("mb_convert_encoding('a', 'SJIS')", None),
    // The letters of a value for HTML, for XML and for each kind of quote.
    (
        "htmlspecialchars(\"<a href='x' b=\\\"y\\\">&é\", ENT_QUOTES | ENT_XML1, 'UTF-8')",
        Some(r##""&lt;a href=&apos;x&apos; b=&quot;y&quot;&gt;&amp;\u00e9""##),
    ),
    (
        "htmlspecialchars(\"<a href='x' b=\\\"y\\\">&é\", ENT_QUOTES | ENT_SUBSTITUTE)",
        Some(r##""&lt;a href=&#039;x&#039; b=&quot;y&quot;&gt;&amp;\u00e9""##),
    ),
    (
        "htmlspecialchars(\"<a href='x' b=\\\"y\\\">&é\", ENT_COMPAT)",
        Some(r##""&lt;a href='x' b=&quot;y&quot;&gt;&amp;\u00e9""##),
    ),
    (
        "htmlspecialchars(\"<a href='x' b=\\\"y\\\">&é\", ENT_NOQUOTES)",
        Some(r##""&lt;a href='x' b=\"y\"&gt;&amp;\u00e9""##),
    ),
    (
        "htmlspecialchars('&amp;', ENT_QUOTES, 'UTF-8', false)",
        None,
    ),
    (
        "mb_trim(\"\\u{3000}\\u{a0} \\u{180e}\\u{85}\\u{feff}a \\0\")",
        Some(r##""\ufeffa""##),
    ),
    (
        "mb_ltrim(\"\\u{2003}\\u{200b}a \")",
        Some(r##""\u200ba ""##),
    ),
    ("mb_rtrim(\" a\\u{2028}\\u{205f}\")", Some(r##"" a""##)),
    (
        "bin2hex(hash('sha256', 'a', true))",
        Some(r##""ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb""##),
    ),
    (
        "bin2hex(sha1('a', true))",
        Some(r##""86f7e437faa5a7fce15d1ddcb9eaeaea377667b8""##),
    ),
    // An assignment is a value wherever one goes.
    (
        "[strtoupper($x = strtolower('AB') . 'c'), $x]",
        Some(r##"["ABC","abc"]"##),
    ),
    (
        "(function () { $f = fn () => fn ($n) => $n + 1; return [max($y = ($f)()(3), 2), $y]; })()",
        Some(r##"[4,4]"##),
    ),
    // foreach by reference: the variable is the element.
    (
        "(function () { $a = [1, 2]; foreach ($a as &$x) { $x *= 2; } unset($x); return $a; })()",
        Some(r##"[2,4]"##),
    ),
    (
        "(function () { $a = [1, 2]; foreach ($a as &$x) $x = \"<{$x}>\"; return $a; })()",
        Some(r##"["<1>","<2>"]"##),
    ),
    (
        "(function () { $d = ['rows' => [['a' => 1], ['a' => 2]], 't' => 0]; foreach ($d['rows'] as $i => &$row) { if ($i === 1) { continue; } $row['b'] = $row['a'] * 2; $d['t'] += $row['a']; } unset($row); return $d; })()",
        Some(r##"{"rows":[{"a":1,"b":2},{"a":2}],"t":1}"##),
    ),
    (
        "(function () { $d = [['x' => [1, 2]], ['x' => [3]]]; foreach ($d as &$g) { foreach ($g['x'] as &$n) { $n++; } unset($n); } unset($g); return $d; })()",
        Some(r##"[{"x":[2,3]},{"x":[4]}]"##),
    ),
    (
        "(function () { $a = [1, 2, 3]; foreach ($a as &$x) { if ($x === 2) { break; } $x = 0; } unset($x); $x = 5; return [$a, $x]; })()",
        Some(r##"[[0,2,3],5]"##),
    ),
    (
        "(function () { $a = [1, 2]; foreach ($a as &$x) { $x++; } $x = 9; return $a; })()",
        None,
    ),
    (
        "(function () { $a = [1, 2]; foreach ($a as &$x) { if (count($a) < 4) { $a[] = $x; } } unset($x); return $a; })()",
        None,
    ),
    // A loop with nothing in it, and members and functions that a value names.
    (
        "(function () { for ($i = 0, $j = 5; $i < $j; $i++, $j--); return [$i, $j]; })()",
        Some(r##"[3,2]"##),
    ),
    (
        "(function () { $m = 'upper'; return [\\Illuminate\\Support\\Str::{$m}('a'), \\Illuminate\\Support\\Str::$m('b')]; })()",
        Some(r##"["A","B"]"##),
    ),
    (
        "(function () { $m = 'map'; return collect([1])->{$m}(fn ($n) => $n + 1)->$m(fn ($n) => $n * 2)->all(); })()",
        Some(r##"[4]"##),
    ),
    (
        "(function () { $o = (object) ['a' => 1]; $k = 'a'; return [$o->{$k}, $o->$k, $o->{'a'}]; })()",
        Some(r##"[1,1,1]"##),
    ),
    (
        "(new class { public function __invoke($x) { return $x * 2; } })(4)",
        Some(r##"8"##),
    ),
    (
        "(function () { $f = ['a' => fn ($n) => $n + 1]; return [($f['a'])(1), $f['a'](2)]; })()",
        Some(r##"[2,3]"##),
    ),
    ("(true ? fn () => 1 : fn () => 2)()", Some(r##"1"##)),
    ("('strtoupper')('a')", Some(r##""A""##)),
    // filter_var().
    (
        "array_map(fn ($v) => filter_var($v, FILTER_VALIDATE_INT), ['-0', '+5', ' 7 ', '07', '', '-', '1.0', '9223372036854775808', '-9223372036854775808', 5, 1.5, true])",
        Some(r##"[0,5,7,false,false,false,false,false,-9223372036854775808,5,false,1]"##),
    ),
    (
        "array_map(fn ($v) => filter_var($v, FILTER_VALIDATE_BOOL, FILTER_NULL_ON_FAILURE), ['ON', 'Off', ' no ', '', null, false, 1, 'x', '2'])",
        Some(r##"[true,false,false,false,false,false,true,null,null]"##),
    ),
    (
        "array_map(fn ($v) => filter_var($v, FILTER_VALIDATE_EMAIL), ['a.b+c@x-y.es', 'a..b@x.es', '.a@x.es', 'a@x.1s', 'a@x', 'a@-x.es', 'ñ@x.es', 'a@x_y.es', \"a@b.co\\n\", 'a@b@c.es', 'a@x.e-s', 'a@x.s1', 'a b@x.es', 'a@x..es', 'a@x.es.'])",
        Some(
            r##"["a.b+c@x-y.es",false,false,false,false,false,false,false,false,false,"a@x.e-s","a@x.s1",false,false,false]"##,
        ),
    ),
    ("filter_var('\"a b\"@x.es', FILTER_VALIDATE_EMAIL)", None),
    // BCMath cuts the decimals that are over, without rounding.
    (
        "[bcadd('-0.001', '0', 2), bcsub('1', '1.001', 2), bcmul('1.234', '5.1', 3), bcdiv('10', '3', 4), bcdiv('-1', '3', 0), bcmod('10.5', '0.4', 2), bcmod('-10', '3')]",
        Some(r##"["0.00","0.00","6.293","3.3333","0","0.10","-1"]"##),
    ),
    (
        "[bcadd('99999999999999999999', '1', 3), bcadd('+5', '007', 1), bcadd(5, 1.5, 1), bcmul(num1: '2', num2: '3', scale: 1), bcadd('1', '2')]",
        Some(r##"["100000000000000000000.000","12.0","6.5","6.0","3"]"##),
    ),
    (
        "[bccomp('1.001', '1.002', 2), bccomp('-1', '-2'), bccomp('0', '-0.001', 2), bccomp('2', '10')]",
        Some(r##"[0,1,0,-1]"##),
    ),
    ("bcadd('abc', '1')", None),
    ("bcdiv('1', '0')", None),
    // What PHP writes of a value.
    (
        "var_export([1, 'a' => null, 'b' => [true, 1.0], 'c' => []], true)",
        Some(
            r##""array (\n  0 => 1,\n  'a' => NULL,\n  'b' => \n  array (\n    0 => true,\n    1 => 1.0,\n  ),\n  'c' => \n  array (\n  ),\n)""##,
        ),
    ),
    (
        "var_export(\"it's a\\0b\\\\n\", true)",
        Some(r##""'it\\'s a' . \"\\0\" . 'b\\\\n'""##),
    ),
    ("escapeshellarg(\"it's\")", Some(r##""'it'\\''s'""##)),
    (
        "bin2hex(pack('a5', 'ab') . pack('A5', 'ab') . pack('a*', 'xyz') . pack('n*', 1, 2) . pack('C3', 1, 2, 3) . pack('v', 258) . pack('P', 1) . pack('H*', 'ff00') . pack('NV', 1, 1))",
        Some(
            r##""6162000000616220202078797a0001000201020302010100000000000000ff000000000101000000""##,
        ),
    ),
    (
        "\\Illuminate\\Support\\Str::ascii('ñandú @ 1')",
        Some(r##""nandu @ 1""##),
    ),
    ("\\Illuminate\\Support\\Str::ascii('ß')", None),
    ("\\Illuminate\\Support\\Str::ascii(\"a\\nb\")", None),
    // CSV, and a stream in memory.
    (
        "[str_getcsv('a,\"b \"\"c\"\"\",d'), str_getcsv(''), str_getcsv(' a , \"b\" x,\"c\"y'), str_getcsv('\"a\\\"b\",c'), str_getcsv('a;b,', ';')]",
        Some(r##"[["a","b \"c\"","d"],[null],[" a ","b x","cy"],["a\\\"b","c"],["a","b,"]]"##),
    ),
    (
        "(function () { $h = fopen('php://memory', 'w+b'); fwrite($h, \"a,\\\"x\\ny\\\"\\r\\n\\n1,2\"); rewind($h); $r = []; while (($l = fgetcsv($h, 0, ',')) !== false) { $r[] = [$l, feof($h), ftell($h)]; } return [$r, feof($h)]; })()",
        Some(r##"[[[["a","x\ny"],false,9],[[null],false,10],[["1","2"],true,13]],true]"##),
    ),
    (
        "(function () { $h = fopen('php://temp', 'r+'); fputcsv($h, ['a\\\\\"b', \"t\\ta\", '', null, true, 1.5, ' x'], ';'); rewind($h); return stream_get_contents($h); })()",
        Some(r##""\"a\\\"b\";\"t\ta\";;;1;1.5;\" x\"\n""##),
    ),
    (
        "(function () { $h = fopen('php://memory', 'w+'); fwrite($h, \"one\\ntwo\"); rewind($h); return [fgets($h), feof($h), fgets($h), feof($h), fgets($h), is_resource($h), fclose($h), is_resource($h), gettype($h)]; })()",
        Some(r##"["one\n",false,"two",true,false,true,true,false,"resource (closed)"]"##),
    ),
    (
        "(function () { $h = fopen('php://memory', 'w+'); fwrite($h, 'abcdef'); fseek($h, 2); $x = fread($h, 2); fwrite($h, 'X'); rewind($h); return [$x, stream_get_contents($h), feof($h), ftell($h), is_object($h), gettype($h)]; })()",
        Some(r##"["cd","abcdXf",true,6,false,"resource"]"##),
    ),
    // The arguments of PHP's functions by their names.
    (
        "array_slice([1, 2, 3], 1, preserve_keys: true)",
        Some(r##"{"1":2,"2":3}"##),
    ),
    (
        "array_filter([1, null, 2], mode: ARRAY_FILTER_USE_KEY, callback: fn ($k) => $k > 0)",
        Some(r##"{"1":null,"2":2}"##),
    ),
    (
        "[in_array('1', [1], strict: true), number_format(num: 1.5, decimals: 2), explode(separator: ',', string: 'a,b'), round(num: 1.255, precision: 2)]",
        Some(r##"[false,"1.50",["a","b"],1.26]"##),
    ),
    // A date of another timezone is written without its offset.
    (
        "(string) \\Carbon\\Carbon::parse('2024-02-29 23:59:59')->tz('America/New_York')",
        Some(r##""2024-02-29 18:59:59""##),
    ),
    (
        "(string) \\Carbon\\Carbon::parse('1771-06-01 08:30:00')->tz('America/New_York')",
        None,
    ),
    // The first 48 bits of a UUIDv7 are its time.
    (
        "substr((string) \\Illuminate\\Support\\Str::uuid7(\\Carbon\\Carbon::parse('2026-01-01 10:00:00')), 0, 15)",
        Some(r#""019b78ff-f900-7""#),
    ),
    ("(function () { return 5; })->bindTo(null)()", Some(r#"5"#)),
    (
        "\\Closure::bind(fn (int $a) => $a + 1, null, null)(4)",
        Some(r#"5"#),
    ),
    (
        "(new \\Illuminate\\Database\\Eloquent\\ModelNotFoundException)->setModel('App\\Models\\User', [1, 2])->getMessage()",
        Some(r#""No query results for model [App\\Models\\User] 1, 2""#),
    ),
    (
        "(new \\Illuminate\\Database\\Eloquent\\ModelNotFoundException)->setModel('App\\Models\\User')->getMessage()",
        Some(r#""No query results for model [App\\Models\\User].""#),
    ),
    (
        "(new \\Illuminate\\Database\\Eloquent\\ModelNotFoundException)->setModel('A', 5)->getIds()",
        Some(r#"[5]"#),
    ),
    (
        "(function () { try { throw (new \\Illuminate\\Database\\Eloquent\\ModelNotFoundException)->setModel('A', [3]); } catch (\\RuntimeException $e) { return $e->getMessage(); } })()",
        Some(r#""No query results for model [A] 3""#),
    ),
    // A few more that the second replay found.
    ("data_get(['x.y' => 1], 'x.y', 'd')", Some(r#""d""#)),
    ("boolval(collect([]))", Some("true")),
    ("(bool) collect([])", Some("true")),
    ("sprintf('%.2f', -0.0)", Some(r#""0.00""#)),
    (
        "\\Illuminate\\Support\\Arr::integer([1, 0], '1', 'a')",
        None,
    ),
    // pluck() of nothing is the item.
    ("collect(['b', [1]])->pluck(null)", Some(r#"["b",[1]]"#)),
    ("collect(['a' => 2])->pluck(null)", Some("[2]")),
    // A date that a closure, or an array that has it, changes.
    (
        "(function () { $d = \\Carbon\\Carbon::parse('2026-01-01'); collect([1, 2])->each(fn ($n) => $d->addDays($n)); return $d->toDateString(); })()",
        Some(r#""2026-01-04""#),
    ),
    (
        "(function () { $d = \\Carbon\\Carbon::parse('2026-01-01'); return collect([1, 2])->map(fn ($n) => $d->addDays($n)->toDateString())->all(); })()",
        Some(r#"["2026-01-02","2026-01-04"]"#),
    ),
    (
        "(function () { $d = \\Carbon\\Carbon::parse('2026-01-01'); (function ($to) { $to->addDay(); })($d); return $d->toDateString(); })()",
        Some(r#""2026-01-02""#),
    ),
    (
        "(function () { $a = ['d' => \\Carbon\\Carbon::parse('2026-01-01')]; $a['d']->addDay(); return $a['d']->toDateString(); })()",
        Some(r#""2026-01-02""#),
    ),
    // All that hold a date see what a method changes in it, and nothing says it of one that a call gave.
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = ['x' => $a, 'y' => $a->copy()]; $a->addDay(); return $b['x']->toDateString() . $b['y']->toDateString(); })()",
        Some(r#""2026-02-012026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = ['x' => $a]; $c = $b; $c['x']->addDay(); return $a->toDateString() . $b['x']->toDateString(); })()",
        Some(r#""2026-02-012026-02-01""#),
    ),
    (
        "(function () { $l = [\\Carbon\\Carbon::parse('2026-01-01'), \\Carbon\\Carbon::parse('2026-02-01')]; foreach ($l as $d) { $d->addDay(); } return $l[0]->toDateString() . $l[1]->toDateString(); })()",
        Some(r#""2026-01-022026-02-02""#),
    ),
    (
        "(function () { $l = [\\Carbon\\Carbon::parse('2026-01-01')]; $d = $l[0]; $d = $d->copy()->addDay(); return $l[0]->toDateString() . $d->toDateString(); })()",
        Some(r#""2026-01-012026-01-02""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = fn () => $a->addDay(); $f(); $f(); return $a->toDateString(); })()",
        Some(r#""2026-02-02""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = function (\\Carbon\\Carbon $d) { $d->addDay(); return $d; }; $b = $f($a); $b->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $a->endOfDay(); return $a->format('Y-m-d H:i:s.u'); })()",
        Some(r#""2026-01-31 23:59:59.999999""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $a->endOfDay(); $a->startOfDay(); return $a->format('Y-m-d H:i:s.u'); })()",
        Some(r#""2026-01-31 00:00:00.000000""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a; $a = \\Carbon\\Carbon::parse('2026-05-05'); $a->addDay(); return $b->toDateString(); })()",
        Some(r#""2026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a; $a = $a->copy(); $a->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-02-012026-01-31""#),
    ),
    (
        "(function () { [$a, $b] = [\\Carbon\\Carbon::parse('2026-01-31'), \\Carbon\\Carbon::parse('2026-03-31')]; $c = $a; $c->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-02-012026-03-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = []; $l[] = $a; $l[] = $a; $l[1]->addDay(); return $l[0]->toDateString() . $a->toDateString(); })()",
        Some(r#""2026-02-012026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $c = collect([$a]); $c->first()->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $c = collect([$a]); $c->each(fn ($d) => $d->addDay()); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $c = collect([$a]); $a->addDay(); return $c->first()->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = true ? $a : null; $b->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a ?? null; $b->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\CarbonImmutable::parse('2026-01-31'); $l = ['x' => $a]; $l['x']->addDay(); $b = $a; $b->addDay(); return $a->toDateString() . $l['x']->toDateString(); })()",
        Some(r#""2026-01-312026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\CarbonImmutable::parse('2026-01-31'); $m = $a->toMutable(); $m->addDay(); return $a->toDateString() . $m->toDateString(); })()",
        Some(r#""2026-01-312026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $i = $a->toImmutable(); $a->addDay(); return $i->toDateString() . $a->toDateString(); })()",
        Some(r#""2026-01-312026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); return [$a->addDay()->toDateString(), $a->addDay()->toDateString(), $a->toDateString()]; })()",
        Some(r#"["2026-02-01","2026-02-02","2026-02-02"]"#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $a->addDay()->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-02-02""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); ($b = $a)->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-02-012026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $d = $a->diffInDays($a->addDays(3)); return [$d, $a->toDateString()]; })()",
        Some(r#"[0,"2026-02-03"]"#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31 10:00:00'); $a->setTime(8, 30); return $a->toDateTimeString(); })()",
        Some(r#""2026-01-31 08:30:00""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31 10:00:00'); $k = 'x'; $l = [$k => $a]; $l[$k]->addHour(); return $l['x']->toDateTimeString() . $a->toDateTimeString(); })()",
        Some(r#""2026-01-31 11:00:002026-01-31 11:00:00""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = ['a' => ['b' => $a]]; $l['a']['b']->addDay(); return json_encode([$l['a']['b']->toDateString(), $a->toDateString()]); })()",
        Some(r#""[\"2026-02-01\",\"2026-02-01\"]""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = max($a, \\Carbon\\Carbon::parse('2025-01-01')); $b->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $s = '2026-01-31 00:00:00'; $a = \\Carbon\\Carbon::parse($s); $a->addDay(); return $s . $a->toDateString(); })()",
        Some(r#""2026-01-31 00:00:002026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = \\Carbon\\Carbon::parse('2026-01-31'); $a->addDay(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2026-02-012026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [$a]; [$x] = $l; $x->addDay(); return $a->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [...[$a]]; $l[0]->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = fn (...$d) => $d[0]->addDay(); $f($a); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); return $a->copy()->addDay()->isSameDay($a->addDay()); })()",
        Some(r#"true"#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = function () use ($a) { return $a; }; $f()->addDay(); return $a->toDateString(); })()",
        None,
    ),
    (
        "(function () { $l = ['x' => \\Carbon\\Carbon::parse('2026-01-31')]; $d = array_values($l)[0]; $d->addDay(); return $l['x']->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $c = collect(['d' => $a]); $a->addDay(); return json_encode($c->map(fn ($d) => $d->toDateString())); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [$a]; $m = array_map(fn ($d) => $d->addDay()->toDateString(), $l); return $m[0] . $l[0]->toDateString(); })()",
        None,
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a->copy(); $b->addDay(); $a->addDays(5); return $b->toDateString() . $a->toDateString(); })()",
        Some(r#""2026-02-012026-02-05""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = fn ($d = null) => ($d ?? $a)->copy()->addDay()->toDateString(); return $f() . $f($a) . $a->toDateString(); })()",
        Some(r#""2026-02-012026-02-012026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [$a]; $l[0] = $a->copy()->addDay(); $l[0]->addDay(); return $l[0]->toDateString() . $a->toDateString(); })()",
        Some(r#""2026-02-022026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = ['p' => 1, 'q' => $a]; $l['p'] = 2; $a->addDay(); return $l['p'] . $l['q']->toDateString(); })()",
        Some(r#""22026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [$a, 1]; unset($l[1]); $a->addDay(); return $l[0]->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); foreach ([1, 2] as $n) { $a->addDays($n); $s[] = $a->toDateString(); $t[] = $a; } return [$s, $t[0]->toDateString()]; })()",
        Some(r#"[["2026-02-01","2026-02-03"],"2026-02-03"]"#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); return [$a->toDateString(), [$a, $a->addDay()][0]->toDateString()]; })()",
        Some(r#"["2026-01-31","2026-02-01"]"#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = fn ($x, $y) => $x->toDateString() . $y->toDateString(); return $f($a, $a->addDay()); })()",
        Some(r#""2026-02-012026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $l = [\\Carbon\\Carbon::parse('2027-01-01'), $a]; sort($l); $a->addDay(); return $l[0]->toDateString(); })()",
        None,
    ),
    // Each length takes a way of its own.
    (
        "hash('sha256', implode('', array_map(fn ($size) => hash('xxh128', substr(str_repeat('aB3é-ñ z@acme.test,', 20), 0, $size)), range(0, 240))))",
        Some(r#""f88e2822fdac4398c06d5d66bbb4215ff76eab8c8f0d21c381a87120b0021dad""#),
    ),
    // Another one that it makes leaves the first as it was.
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $n = 0; $f = function () use (&$n, $a) { $n++; $a->addDay(); }; $f(); $f(); return $n . $a->toDateString(); })()",
        Some(r#""22026-02-02""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = function () use (&$a) { $a->addDay(); }; $f(); $f(); return $a->toDateString(); })()",
        Some(r#""2026-02-02""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = $a; $f = function () use (&$a) { $a = \\Carbon\\Carbon::parse('2027-05-05'); $a->addDay(); }; $f(); return $a->toDateString() . $b->toDateString(); })()",
        Some(r#""2027-05-062026-01-31""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = function () use (&$a) { $a->addDay(); }; $g = function () use ($a) { $a->addDay(); return $a->toDateString(); }; $f(); $x = $g(); $a = \\Carbon\\Carbon::parse('2030-01-01'); return $x . $g() . $a->toDateString(); })()",
        Some(r#""2026-02-022026-02-032030-01-01""#),
    ),
    (
        "(function () { $l = []; $d = \\Carbon\\Carbon::parse('2026-01-31'); $f = function () use (&$l, $d) { $l[] = $d; $l[] = $d->copy(); }; $f(); $d->addDay(); return $l[0]->toDateString() . $l[1]->toDateString(); })()",
        Some(r#""2026-02-012026-01-31""#),
    ),
    (
        "(function () { $last = null; $f = function ($d) use (&$last) { $last = $d; }; $a = \\Carbon\\Carbon::parse('2026-01-31'); $f($a); $a->addDay(); return $last->toDateString(); })()",
        Some(r#""2026-02-01""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $b = (clone $a)->addDay(); $c = clone $a; $c->addDays(3); return $a->toDateString() . $b->toDateString() . $c->toDateString(); })()",
        Some(r#""2026-01-312026-02-012026-02-03""#),
    ),
    (
        "(function () { $a = \\Carbon\\Carbon::parse('2026-01-31'); $f = fn ($n) => (clone $a)->addDays($n); $x = $f(1); $a->addDay(); return $a->toDateString() . $x->toDateString(); })()",
        Some(r#""2026-02-012026-02-01""#),
    ),
    (
        "(function () { $d = \\Carbon\\Carbon::parse('2026-01-01'); return collect([1, 2])->map(fn ($n) => $d->copy()->addDays($n)->toDateString())->all(); })()",
        Some(r#"["2026-01-02","2026-01-03"]"#),
    ),
    (
        "(function () { $d = \\Carbon\\CarbonImmutable::parse('2026-01-01'); return collect([1, 2])->map(fn ($n) => $d->addDays($n)->toDateString())->all(); })()",
        Some(r#"["2026-01-02","2026-01-03"]"#),
    ),
    (
        "(function () { $a = ['d' => \\Carbon\\Carbon::parse('2026-01-01')]; return $a['d']->copy()->addDay()->toDateString().$a['d']->toDateString(); })()",
        Some(r#""2026-01-022026-01-01""#),
    ),
];

/// Of strcmp() PHP gives what memcmp() of the C library does: -1 or 1 on arm64, and other numbers on x86-64. The
/// comparisons that read the sign have the same answer on all of them, and those that read the size need PHP.
#[test]
fn the_size_of_what_strcmp_gives_needs_php() {
    for (code, expected) in [
        ("strcmp('b', 'a') > 0", Some("true")),
        ("strcmp('a', 'b') < 0 && 0 > strcmp('a', 'b')", Some("true")),
        ("strcmp('a', 'b') <=> 0", Some("-1")),
        (
            "strcmp('a', 'b') === 0 || strcmp('a', 'b') == 1",
            Some("false"),
        ),
        ("strcmp('a', 'b') ? 'other' : 'same'", Some("\"other\"")),
        ("!strcmp('a', 'b')", Some("false")),
        ("-strcmp('a', 'b') > 0", Some("true")),
        (
            "(function () { $a = strcmp('a', 'b'); return $a < 0; })()",
            Some("true"),
        ),
        // PHP itself gives these.
        (
            "[strcmp('a', 'a'), strcmp('abc', 'a'), strcmp('a', 'abc')]",
            Some("[0,1,-1]"),
        ),
        (
            "[strncmp('abc', 'abd', 2), substr_compare('hello', 'llo', -3)]",
            Some("[0,0]"),
        ),
        (
            "['b' <=> 'a', 'a' <=> 'z', strcasecmp('A', 'd'), strncasecmp('Ab', 'ad', 2)]",
            Some("[1,-1,-3,-2]"),
        ),
        (
            "[substr_compare('HELLO', 'la', 3, 2, true), strnatcmp('a10', 'a9'), strnatcasecmp('A1', 'b1')]",
            Some("[14,1,-1]"),
        ),
        // The size of these is the one of the machine.
        ("strcmp('a', 'b')", None),
        ("strcmp('a', 'b') === -1", None),
        ("strcmp('a', 'c') < -1", None),
        ("strcmp('a', 'b') + 1", None),
        ("[strncmp('b', 'a', 1)]", None),
        ("substr_compare('hello', 'help', 0)", None),
        ("strcmp('a', 'b') + 5 > 0", None),
        ("abs(strcmp('a', 'b')) < 0", None),
        (
            "array_map(fn ($text) => strcmp($text, 'b'), ['a']) < 0",
            None,
        ),
        (
            "(function () { switch (strcmp('a', 'b')) { case -1: return 1; } return 2; })() < 0",
            None,
        ),
        (
            "(function () { $a = strcmp('a', 'b'); return $a; })()",
            None,
        ),
    ] {
        let given = evaluated_json(code);
        match expected {
            Some(expected) => assert_eq!(given.as_deref(), Ok(expected), "{code}"),
            None => assert!(
                given
                    .as_ref()
                    .is_err_and(|error| error.contains("needs PHP")),
                "{code}: {given:?}"
            ),
        }
    }
    // The next step has the result of this one.
    within_an_application("the size of strcmp()", || {
        let kept = rust_backend::evaluated("strcmp('a', 'b')", vec![])?;
        let next = |code: &str| rust_backend::evaluated(code, vec![kept.clone()]);
        assert_eq!(next("$order < 0\0order")?, Bool(true));
        assert!(needs_php(&next("$order + 1\0order").unwrap_err()));
        let says = |matcher: &str, want: i64| {
            rust_backend::language::matches_unsized(&kept, matcher, &Int(want))
        };
        assert_eq!(says("toBeLessThan", 0)?, Some(true));
        assert_eq!(says("toBeInt", 0)?, Some(true));
        assert_eq!(says("toBe", 0)?, Some(false));
        assert!(needs_php(&says("toBe", -1).unwrap_err()));
        Ok(())
    });
}

/// The dates that a step gives to the test, which has them whole.
#[test]
fn the_end_of_a_unit_keeps_its_microseconds() {
    let parsed = "\\Carbon\\Carbon::parse('2026-01-31')";
    for (code, expected) in [
        (
            "['at' => DATE->endOfDay()]",
            "['at' => '2026-01-31 23:59:59.999999']",
        ),
        (
            "(function () { $d = DATE; $e = $d->copy()->endOfMonth(); return [$d, $e]; })()",
            "[0 => '2026-01-31 00:00:00', 1 => '2026-01-31 23:59:59.999999']",
        ),
        (
            "DATE->endOfYear()->copy()->addDay()",
            "'2027-01-01 23:59:59.999999'",
        ),
        ("DATE->endOfYear()->utc()", "'2026-12-31 23:59:59.999999'"),
        (
            "DATE->endOfDay()->modify('+1 day')",
            "'2026-02-01 23:59:59.999999'",
        ),
        ("DATE->endOfDay()->startOfDay()", "'2026-01-31 00:00:00'"),
    ] {
        let given = rust_backend::evaluated(&code.replace("DATE", parsed), vec![]).unwrap();
        assert_eq!(written_value(&given), expected, "{code}");
    }
    // The same date, which has changed though its text here has not. Of min() nothing says whether it is.
    let changed = "(function () { $d = DATE->setTime(23, 59, 59); $e = $d->endOfDay(); return $e->diffInDays($d); })()";
    let given = |date: &str| rust_backend::evaluated(&changed.replace("DATE", date), vec![]);
    assert_eq!(given(parsed).unwrap(), Float(0.0));
    assert!(needs_php(
        &given(&format!("{parsed}->min({parsed})")).unwrap_err()
    ));
}

/// What PHPUnit 13 says of `expect($a)->toEqualCanonicalizing($b)`; None where another version says something else.
#[test]
fn arrays_are_equal_in_any_order_as_phpunit_has_it() {
    let equal = |a: &Value, b: &Value| {
        Ok(!matches!((a, b), (Array(_), _) | (_, Array(_))) && loosely(a, b))
    };
    let value = |code: &str| rust_backend::php(code, vec![]).unwrap();
    for (a, b, expected) in [
        ("[3, 1, 2]", "[1, 2, 3]", Some(true)),
        ("[1, 1, 2]", "[2, 2, 1]", Some(false)),
        ("[0, '10']", "[0, 10]", Some(true)),
        ("['aB', '0']", "['aB', 0]", Some(true)),
        ("['x' => 1, 'y' => 2]", "['y' => 2, 'x' => 1]", Some(true)),
        (
            "[['id' => 2], ['id' => 1]]",
            "[['id' => 1], ['id' => 2]]",
            Some(true),
        ),
        ("[[2, 1], [3]]", "[[3], [1, 2]]", Some(true)),
        ("[1 => 1]", "[1]", None),
        ("['a' => 1, 'b' => 2]", "[1, 2]", None),
        ("['10', '1a', '9']", "['9', '10', '1b']", None),
    ] {
        let given = rust_backend::language::equal_in_any_order(&value(b), &value(a), &equal);
        assert_eq!(given.ok(), expected, "{a} and {b}");
    }
}

#[test]
fn a_pattern_is_only_for_a_text() {
    let matches =
        |subject: Value| rust_backend::step(21, vec![subject, text("toMatch"), text("/5/")]);
    assert_eq!(matches(text("15")).unwrap(), Bool(true));
    assert!(
        matches(Int(15))
            .unwrap_err()
            .to_string()
            .contains("only for a text")
    );
}

/// PHP reads the variable before or after the change, depending on the rest of the expression.
#[test]
fn a_variadic_by_reference_that_changes_needs_php() {
    let run = |code: &str| rust_backend::php(code, Vec::new());
    // PHP has [2, 6]: each variable has its own value, and not the array of the parameter.
    let error = run(
        "(function () { $f = function (&$a, &...$rest) { $a++; $rest[0]++; }; $x = 1; $y = 5; $f($x, $y); return [$x, $y]; })()",
    );
    let error = error.unwrap_err().to_string();
    assert!(error.contains("needs PHP"), "{error}");
}

#[test]
fn a_function_that_could_reach_an_argument_by_reference_in_two_ways_needs_php() {
    // What PHP gives, which is not what a copy given back would give.
    for (code, php) in [
        (
            "$f = function (&$a, &$b) { $a++; $b++; }; $x = 1; $f($x, $x); return $x;",
            "3",
        ),
        (
            "$f = function (&$a, &$b) { $a++; return $b; }; $x = 1; return $f($x, $x);",
            "2",
        ),
        (
            "$f = function (&$a, &...$rest) { $a++; return $rest[0]; }; $x = 1; return $f($x, $x);",
            "2",
        ),
        (
            "$x = 1; $f = function (&$a) use (&$x) { $a++; $x += 10; }; $f($x); return $x;",
            "12",
        ),
        (
            "$x = 1; $f = function (&$a) use (&$x) { $x += 10; return $a; }; return $f($x);",
            "11",
        ),
        (
            "$x = 1; $f = function (&$a) use (&$x) { $a++; return $x; }; return [$f($x), $x];",
            "[2,2]",
        ),
        (
            "$f = function (&$a) { $a++; }; $r = [1, 2, 3]; $i = 0; $f($r[$i++]); return [$r, $i];",
            "[[2,2,3],1]",
        ),
        (
            "$f = function (&$a, &$i) { $i = 1; $a = 9; }; $r = [1, 2]; $i = 0; $f($r[$i], $i); return $r;",
            "[9,2]",
        ),
        (
            "$o = new ArrayObject(); $o->n = 1; $f = function (&$a) use ($o) { $a++; return $o->n; }; return $f($o->n);",
            "2",
        ),
        (
            "$o = (object) ['value' => 1]; $f = function (&$a) use ($o) { $a++; return $o->value; }; return $f($o->value);",
            "2",
        ),
        (
            "$o = (object) ['value' => 1]; $g = fn () => $o->value; $f = function (&$a) use ($g) { $a++; return $g(); }; return $f($o->value);",
            "2",
        ),
        (
            "$o = (object) ['value' => 1]; $f = function (&$a, $b) { $a++; return $b->value; }; return $f($o->value, $o);",
            "2",
        ),
        (
            "$o = (object) ['value' => 1]; $p = $o; $f = function (&$a, &$b) { $a++; return $b; }; return $f($o->value, $p->value);",
            "2",
        ),
        (
            "$f = function (&$a, $b) { $a++; return $b; }; $x = 1; $f($x, $x = 5); return $x;",
            "6",
        ),
        (
            "$f = function (&$a) { $a = 1; return function () use (&$a) { $a++; }; }; $x = 0; $g = $f($x); $g(); return $x;",
            "2",
        ),
        (
            "$f = function (&$a) { $a = 9; }; $c = collect([1, 2]); $f($c[0]); return $c->all();",
            "[1,2]",
        ),
        (
            "$f = function (&$a) { $a = \\Carbon\\Carbon::parse('2026-01-02'); }; $x = 'a'; $f($x); return is_string($x);",
            "false",
        ),
    ] {
        let error = rust_backend::php(&format!("(function () {{ {code} }})()"), Vec::new());
        let error = error.map_err(|error| error.to_string());
        assert!(
            error
                .as_ref()
                .is_err_and(|error| error.contains("needs PHP")),
            "{code}: PHP gives {php}, and here {error:?}"
        );
    }
    // One way only: other arguments may read it.
    let one = "(function () { $f = function (&$a, $by, &$b) { $a += $by; $b = 'b'; }; $x = 1; $r = [[1]]; $k = 0; $new = null; $f($x, $x, $r[$k][0]); $f($x, 1, $new); return json_encode([$x, $r, $new]); })()";
    assert_eq!(
        rust_backend::php(one, Vec::new()).unwrap(),
        text(r#"[3,[["b"]],"b"]"#)
    );
    // The variable that a test in Rust lends.
    let slot = "(function () { $f = function (&$a, &$b) { $a++; $b['n'] = 2; }; $o = (object) ['value' => 1]; $p = (object) ['value' => ['n' => 1]]; $f($o->value, $p->value); return json_encode([$o, $p]); })()";
    assert_eq!(
        rust_backend::php(slot, Vec::new()).unwrap(),
        text(r#"[{"value":2},{"value":{"n":2}}]"#)
    );
}

#[test]
fn an_increment_within_an_expression_needs_php() {
    for code in [
        "$s[++$i] = $i; return $s;",
        "$s[$i - 1] = ++$i; return $s;",
        "$s[(++$i)] = $i; return $s;",
        "$s[++$i][] = 1; return $s;",
        "$s[++$i] = 1; return $s;",
        "$i += ++$i; return $i;",
        "return $i + (++$i);",
        "return $i + ($x = ++$i);",
        "return [++$i => $i];",
    ] {
        let step = format!("(function ($i) {{ $s = []; {code} }})($a)\0a");
        let result = rust_backend::php(&step, vec![Int(1)]);
        assert!(result.as_ref().is_err_and(needs_php), "{code}: {result:?}");
    }
    // One that the statement doesn't read again has one value.
    for (code, expected) in [
        ("return [++$i];", list![2]),
        (
            "$s[] = ['order' => ++$i]; $s[] = ['order' => ++$i]; return array_column($s, 'order');",
            list![2, 3],
        ),
        (
            "foreach ([5, 6] as $n) { $s[] = $n + --$i; } return $s;",
            list![5, 5],
        ),
    ] {
        let step = format!("(function ($i) {{ $s = []; {code} }})($a)\0a");
        assert_eq!(
            rust_backend::php(&step, vec![Int(1)]).unwrap(),
            expected,
            "{code}"
        );
    }
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |value| {
        value
            .parse()
            .unwrap_or_else(|_| panic!("{name} is a number"))
    })
}

#[test]
fn the_evaluator_gives_what_php_gives() {
    let cases = setting("PHP_FUNCTIONS_CASES", 800);
    let mut random = Random(setting("PHP_FUNCTIONS_SEED", 0x9e37_79b9_7f4a_7c15).max(1));
    let mut php = Command::new("php")
        .args(PHP_SETTINGS)
        .args(["-r", PHP])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("this test runs php");
    let mut stdin = php.stdin.take().unwrap();
    let output = std::thread::spawn(move || php.wait_with_output().unwrap());
    let mut unread = Vec::new();
    for (code, kinds) in EXPRESSIONS {
        // The names of the step's arguments, as the translated tests give them.
        let step = format!("{code}{}", ["\0a", "\0b", "\0c"][..kinds.len()].concat());
        let mut answered = 0;
        for _ in 0..cases {
            let arguments: Vec<Value> = kinds.chars().map(|kind| random.value(kind)).collect();
            let result = match rust_backend::php(&step, arguments.clone()) {
                Ok(result) => Some(result),
                Err(error) if needs_php(&error) => continue,
                // PHP has to throw too.
                Err(_) => None,
            };
            answered += usize::from(result.is_some());
            // One line for each case, also of a code that has several.
            let mut line = format!("{}\t", code.replace('\n', "\u{1}"));
            write_value(
                &Array(
                    arguments
                        .into_iter()
                        .enumerate()
                        .map(|(index, value)| (Int(index as i64), value))
                        .collect(),
                ),
                &mut line,
            );
            line.push('\t');
            match &result {
                Some(result) => write_value(result, &mut line),
                None => line.push('T'),
            }
            writeln!(stdin, "{line}").unwrap();
        }
        // Without this, an evaluator that reads nothing would pass.
        if answered as u64 * 50 < cases {
            unread.push(format!("{code} ({answered} of {cases})"));
        }
    }
    drop(stdin);
    let output = output.join().unwrap();
    let output = String::from_utf8_lossy(&output.stdout);
    let mut lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines.pop(), Some("done"), "PHP stopped before the end");
    // The shortest arguments of each expression say it best.
    lines.sort_by_key(|line| {
        line.split('\t')
            .next()
            .and_then(|length| length.parse::<usize>().ok())
    });
    let mut report = String::new();
    for (code, _) in EXPRESSIONS {
        let found: Vec<&str> = lines
            .iter()
            .filter(|line| line.split('\t').nth(1) == Some(&code.replace('\n', "\u{1}")))
            .copied()
            .collect();
        if !found.is_empty() && !report.contains(&format!("\n{code}: ")) {
            report.push_str(&format!("\n{code}: {} differ\n", found.len()));
            for line in found.iter().take(4) {
                report.push_str(&format!(
                    "    {}\n",
                    line.splitn(3, '\t')
                        .nth(2)
                        .unwrap_or_default()
                        .replace('\t', "  ")
                ));
            }
        }
    }
    assert!(report.is_empty(), "The evaluator and PHP differ:\n{report}");
    assert!(
        unread.is_empty(),
        "The evaluator answers too few cases of: {}",
        unread.join(", ")
    );
}

/// A value in the words of written() in migration/record.php.
fn written_value(value: &Value) -> String {
    match value {
        Null => "null".into(),
        Bool(flag) => flag.to_string(),
        Int(number) => number.to_string(),
        Float(number) => format!("float {:016x}", number.to_bits()),
        Text(bytes) => {
            let mut out = String::from("'");
            for &byte in bytes {
                match byte {
                    7..=13 => out.extend(['\\', b"abtnvfr"[usize::from(byte) - 7] as char]),
                    b'\'' | b'\\' => out.extend(['\\', byte as char]),
                    b' '..=b'~' => out.push(byte as char),
                    _ => out.push_str(&format!("\\{byte:03o}")),
                }
            }
            out + "'"
        }
        Array(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|(key, item)| format!("{} => {}", written_value(key), written_value(item)))
                .collect();
            format!("[{}]", items.join(", "))
        }
        Callback(_) => "a function".into(),
        other => match rust_backend::plain_object(other) {
            Some((class, parts))
                if ["Stringable", "HtmlString"].contains(&rust_backend::short(&class)) =>
            {
                format!(
                    "{} {}",
                    rust_backend::short(&class),
                    written_value(&parts[0].1)
                )
            }
            Some((class, parts)) => {
                let parts = parts
                    .into_iter()
                    .map(|(name, part)| (text(&name), part))
                    .collect();
                let class = rust_backend::short(&class);
                format!("{class} {}", written_value(&Array(parts)))
            }
            None => format!("{other:?}"),
        },
    }
}

/// The expressions of a file, which have what PHP says after a tab: migration/record.php writes it.
#[test]
#[ignore = "migration/record.php runs it"]
fn the_evaluator_gives_what_was_recorded() {
    within_an_application("what was recorded", || {
        let recorded = std::fs::read_to_string(std::env::var("RECORDED")?)?;
        let mut answers = String::new();
        for line in recorded.lines() {
            let (code, expected) = line.split_once('\t').unwrap();
            rust_backend::php(
                "\\Carbon\\Carbon::setTestNow('2026-03-15 10:20:30')",
                vec![],
            )?;
            let given = std::panic::catch_unwind(|| rust_backend::evaluated(code, vec![]))
                .unwrap_or_else(|_| Ok(text("a panic")));
            let given =
                given.and_then(|value| match rust_backend::language::read_unsized(&value) {
                    Some(only) => Err(only.into()),
                    None => Ok(value),
                });
            let (kind, given) = match given {
                Ok(value) => (None, written_value(&value)),
                // What PHP throws, where it does.
                Err(error) if !needs_php(&error) => {
                    let throws = expected.starts_with("throws ");
                    (
                        Some(if throws { "right" } else { "wrong" }),
                        error.to_string(),
                    )
                }
                Err(error) => (Some("needs PHP"), error.to_string()),
            };
            let kind = kind.unwrap_or(if given == expected { "right" } else { "wrong" });
            let given = given.replace(['\n', '\t'], " ");
            answers.push_str(&format!("{kind}\t{code}\t{expected}\t{given}\n"));
        }
        Ok(std::fs::write(std::env::var("ANSWERS")?, answers)?)
    });
}

/// What the evaluator reads of Carbon, which `php -n` doesn't have: PHP's own dates do the same.
#[test]
fn dates_are_what_php_gives() {
    let dates = [
        "2023-01-31 00:00:00",
        "2024-01-31 09:05:07",
        "2024-02-29 13:00:00",
        "2024-12-31 23:59:59",
        "2025-03-30 12:00:00",
        "2026-01-31 00:00:00",
        "2026-03-31 22:00:00",
    ];
    let changes = [
        "+1 month +1 day",
        "+1 day +1 month",
        "-1 day +1 month",
        "+1 month -1 month",
        "+1 year 1 month",
        "+1 week +1 month -2 hours",
        "1 month 1 day ago",
        "today +1 year 1 month",
        "tomorrow +1 month",
        "yesterday +1 month",
        "tomorrow +2 hours",
        "tomorrow +1 year",
        "tomorrow 1 month ago",
        "yesterday 1 month ago",
        "tomorrow 2 hours ago",
    ];
    let moves = [
        ("addMonth", "+1 month"),
        ("subMonth", "-1 month"),
        ("addYear", "+1 year"),
        ("subYears", "-1 year"),
    ];
    let formats = [
        "j",
        "j M Y",
        "D, d F y",
        "n/j/Y G:i",
        "g:i A",
        "h:i:s",
        "l",
        r"Y-m-d\\TH:i",
        "100%",
        "c",
        "H:i:s.u v",
        "U P O T",
    ];
    let mut rust = Vec::new();
    let mut code = String::from("date_default_timezone_set('UTC'); $out = [];");
    for date in dates {
        for (method, change) in moves {
            rust.push(rust_backend::php(&format!("$a->{method}()\0a"), vec![text(date)]).unwrap());
            code.push_str(&format!(
                "$out[] = date('Y-m-d H:i:s',strtotime('{change}',strtotime('{date}')));"
            ));
        }
        for change in changes {
            rust.push(
                rust_backend::php(
                    &format!("$a->modify('{change}')->format('Y-m-d H:i:s')\0a"),
                    vec![text(date)],
                )
                .unwrap(),
            );
            code.push_str(&format!(
                "$out[] = date('Y-m-d H:i:s',strtotime('{change}',strtotime('{date}')));"
            ));
        }
        for format in formats {
            rust.push(
                rust_backend::php(&format!("$a->format('{format}')\0a"), vec![text(date)]).unwrap(),
            );
            code.push_str(&format!("$out[] = date('{format}',strtotime('{date}'));"));
        }
    }
    // Not a guess: a letter without an answer needs PHP.
    let letter = rust_backend::php("$a->format('S')\0a", vec![text(dates[0])]);
    assert!(needs_php(&letter.unwrap_err()));
    let output = Command::new("php")
        .args(PHP_SETTINGS)
        .args(["-r", &format!("{code} echo implode(\"\\n\",$out);")])
        .output()
        .unwrap();
    let rust: Vec<String> = rust
        .into_iter()
        .map(|value| String::from_utf8(value.concat_bytes().unwrap()).unwrap())
        .collect();
    assert_eq!(
        rust,
        String::from_utf8(output.stdout)
            .unwrap()
            .split('\n')
            .collect::<Vec<_>>()
    );
}

#[test]
fn validation_errors_need_a_field_and_a_message() {
    let body = br#"{"errors":{"name":["The name is required."]}}"#;
    let response = Response {
        status: 422,
        headers: Vec::new(),
        body: Some(body.to_vec()),
        json: Default::default(),
    };
    RESPONSES.with_borrow_mut(|all| all.insert(7, std::rc::Rc::new(response)));
    let holds = |errors: &str| {
        rust_backend::php(
            &format!("$a->assertJsonValidationErrors({errors})\0a"),
            vec![Object(7)],
        )
        .is_ok()
    };
    assert!(holds("'name'") && holds("['name']") && holds("['name' => 'required']"));
    assert!(
        holds("['name' => null]") && !holds("['name' => [null]]") && !holds("['email' => null]")
    );
    assert!(
        !holds("[]")
            && !holds("['name' => '']")
            && !holds("['name' => 'other']")
            && !holds("'email'")
    );
}

#[test]
fn a_collection_sorts_as_in_php() {
    let lists = [
        "['10', '9', '9.5']",
        "['b', 'a', '']",
        "['b', 'a', '1']",
        "['v2', '10', 'v1']",
        "['1', '', 'x']",
        "[3, null, 1]",
        "[2.5, null, 1, null]",
        "[true, false]",
        "[null]",
        "['3', 2, 1.5]",
        "[1234567890123456789, '5']",
        "[1234567890123456789, '1234567890123456788', 1234567890123456790]",
        "[-1234567890123456789, 3]",
    ];
    for list in lists {
        for (rust, php) in [("sort", "asort"), ("sortDesc", "arsort")] {
            let code =
                format!("$list = {list}; {php}($list); echo json_encode(array_values($list));");
            let output = std::process::Command::new("php")
                .args(["-r", &code])
                .output()
                .unwrap();
            let expected = String::from_utf8(output.stdout).unwrap();
            let code = format!("json_encode(collect({list})->{rust}()->values()->all())");
            assert_eq!(
                rust_backend::php(&code, Vec::new()).unwrap(),
                text(&expected),
                "{rust} {list}"
            );
        }
    }
    // PHP's order of these depends on where they start.
    let unknown = [
        "['10', '9a', '9']",
        "[0, null]",
        // Floats above 2^53 are not exact.
        "[1234567890123456789, null]",
        "[1.5, 1234567890123456789]",
        "['1e999', '1e1000']",
    ];
    for list in unknown {
        let code = format!("collect({list})->sort()");
        let sorted = rust_backend::php(&code, Vec::new());
        assert!(sorted.as_ref().is_err_and(needs_php), "{list}: {sorted:?}");
    }
}

#[test]
fn a_session_of_the_web_guard_signs_in_as_a_token_does() {
    for guard in ["", ", 'web'", ", 'sanctum'"] {
        let code = format!("$this->actingAs($user{guard})");
        rust_backend::php(&code, vec![Int(1)]).unwrap();
    }
    let other = rust_backend::php("$this->actingAs($user, 'admin')", vec![Int(1)]).unwrap_err();
    assert!(
        other
            .to_string()
            .contains("needs PHP (actingAs(..., \"admin\")"),
        "{other}"
    );
}

#[test]
fn a_relation_kept_in_a_variable_writes_as_the_whole_chain_does() {
    let author = || rust_backend::php("new \\App\\Models\\Author(['id' => 7])", vec![]).unwrap();
    let key = |post: Value| rust_backend::php("$value0->author_id", vec![post]).unwrap();

    let posts = rust_backend::php("$value0->posts()", vec![author()]).unwrap();
    let is = |class: &str| {
        rust_backend::php(
            &format!("$value0->posts() instanceof \\Illuminate\\Database\\Eloquent\\{class}"),
            vec![author()],
        )
    };
    assert_eq!(is("Relations\\Relation").unwrap(), Value::Bool(true));
    assert_eq!(is("Builder").unwrap(), Value::Bool(false));
    assert!(is("Relations\\HasOne").is_err_and(|error| error.to_string().contains("needs PHP")));
    let split =
        rust_backend::php("$value0->make(['title' => 'One'])", vec![posts.clone()]).unwrap();
    let chained =
        rust_backend::php("$value0->posts()->make(['title' => 'One'])", vec![author()]).unwrap();
    assert_eq!((key(split), key(chained)), (Int(7), Int(7)));

    let post = rust_backend::php("new \\App\\Models\\Post([])", vec![]).unwrap();
    let relation = rust_backend::php("$value0->author()", vec![post]).unwrap();
    let post = rust_backend::php("$value0->associate($value1)", vec![relation, author()]).unwrap();
    assert_eq!(key(post), Int(7));

    let read = rust_backend::php("$value0->count()", vec![posts]).unwrap_err();
    assert!(
        read.to_string()
            .contains(r"needs PHP (->posts() of App\Models\Author)"),
        "{read}"
    );
}

#[test]
fn a_copy_of_a_model_leaves_out_what_laravel_does() {
    let copy = |columns: &str| {
        let code = format!(
            "json_encode((new \\App\\Models\\Voucher)->forceFill([{columns}])->replicate()->getAttributes())"
        );
        rust_backend::php(&code, vec![]).map_err(|error| error.to_string())
    };
    assert_eq!(
        copy("'id' => 1, 'created_at' => '2026-01-01 00:00:00', 'name' => 'A'"),
        Ok(Value::from(r#"{"name":"A"}"#))
    );
    let error = copy("'id' => 1, 'code' => 'X'").unwrap_err();
    assert!(error.contains("needs PHP"), "{error}");
}

#[test]
fn no_double_expects_a_call_without_php() {
    let expected = rust_backend::php("mockExpectations()", vec![]).unwrap();
    assert_eq!(expected, Int(0));
}

/// The events of a write, whose row no database of these tests keeps.
mod events_of_models {
    use super::rust_backend::{self, Model, ModelInfo, events, info, remember};
    use super::*;

    fn ticket(columns: &[(&str, &str)], exists: bool) -> Value {
        let attributes: Vec<(String, Value)> = columns
            .iter()
            .map(|(name, value)| ((*name).to_owned(), text(value)))
            .collect();
        let original = if exists {
            attributes.clone()
        } else {
            Vec::new()
        };
        remember(Model {
            class: "App\\Models\\Ticket".into(),
            attributes,
            exists,
            original,
        })
    }

    fn of(code: &str, value: &Value) -> Value {
        rust_backend::php(code, vec![value.clone()]).unwrap()
    }

    fn info_of_ticket() -> &'static ModelInfo {
        info("App\\Models\\Ticket").unwrap()
    }

    #[test]
    fn the_first_answer_of_a_listener_before_a_write_decides() {
        for (title, log, goes_on) in [
            ("a", "first,second,", true),
            ("halt", "first,", true),
            ("stop", "first,", false),
        ] {
            let value = ticket(&[("title", title), ("log", "")], false);
            assert_eq!(
                events::fire(info_of_ticket(), "saving", &value, true).unwrap(),
                goes_on,
                "{title}"
            );
            assert_eq!(of("$value0->log", &value), text(log), "{title}");
        }
    }

    #[test]
    fn a_model_forgets_its_changes() {
        let value = ticket(&[("title", "Old")], true);
        of("$value0->fill(['title' => 'New'])", &value);
        assert_eq!(of("$value0->discardChanges()->title", &value), text("Old"));
        assert_eq!(of("$value0->isDirty()", &value), Value::Bool(false));
    }

    #[test]
    fn what_a_listener_changes_reaches_the_row() {
        let value = ticket(&[("title", "Old"), ("slug", "old"), ("log", "")], true);
        of("$value0->fill(['title' => 'New'])", &value);
        assert_eq!(
            of(
                "[$value0->isDirty(), $value0->isDirty('slug'), $value0->isClean(['slug'])]",
                &value
            ),
            of("[true, false, true]", &value)
        );
        let mut row = vec![("title".to_owned(), text("New"))];
        let mut stored = row.clone();
        assert!(
            events::before(
                info_of_ticket(),
                "updating",
                &mut row,
                &mut stored,
                &mut Some(value.clone())
            )
            .unwrap()
        );
        assert_eq!(
            row,
            [
                ("title".to_owned(), text("New")),
                ("slug".to_owned(), text("new"))
            ]
        );

        let fresh = [("title", "New"), ("slug", "new"), ("log", "")]
            .map(|(name, value)| (name.to_owned(), text(value)));
        events::written(&value, &row, fresh.to_vec()).unwrap();
        events::after(info_of_ticket(), "updated", &value).unwrap();
        assert_eq!(of("$value0->log", &value), text("Old>New,late,"));
        assert_eq!(
            of("$value0->getPrevious()", &value),
            of("['title' => 'Old', 'slug' => 'old']", &value)
        );
        events::synced(&value);
        assert_eq!(
            of(
                "[$value0->getOriginal('title'), $value0->isDirty(), $value0->wasChanged('slug')]",
                &value
            ),
            of("['New', false, true]", &value)
        );
    }

    #[test]
    fn a_public_property_of_a_service_starts_with_what_its_class_says() {
        let busy = rust_backend::object("App\\Support\\Busy", vec![]);
        assert_eq!(of("$value0->table", &busy), text("desks"));
        of("$value0->table = 'copy'", &busy);
        assert_eq!(of("$value0->table", &busy), text("copy"));
        assert!(rust_backend::php("$value0->other", vec![busy]).is_err());
    }

    #[test]
    fn what_a_listener_asks_of_the_context_is_what_the_test_put_there() {
        let asks = |code: &str| rust_backend::php(code, vec![]).unwrap();
        assert_eq!(
            asks("\\Illuminate\\Log\\Context\\Repository::get('busy', false) === true"),
            Bool(false)
        );
        asks("\\Illuminate\\Log\\Context\\Repository::add('busy', true)");
        assert_eq!(
            asks("\\Illuminate\\Log\\Context\\Repository::get('busy', false) === true"),
            Bool(true)
        );
        asks("\\Illuminate\\Log\\Context\\Repository::forget('busy')");
        assert_eq!(
            asks("\\Illuminate\\Log\\Context\\Repository::get('busy', false) === true"),
            Bool(false)
        );
        // The application may have written there too, which a test that uses the facade would ask.
        assert!(
            rust_backend::php(
                "\\Illuminate\\Support\\Facades\\Context::get('busy')",
                vec![]
            )
            .is_err()
        );
    }

    #[test]
    fn a_listener_runs_what_it_asks_of_other_classes_and_a_test_does_not() {
        let value = ticket(&[("title", "Title"), ("slug", ""), ("log", "")], true);
        let class = "App\\Observers\\TicketObserver";
        let marker = rust_backend::object("App\\Support\\Marker", vec![]);
        let observer = rust_backend::object(class, vec![("marker".to_owned(), marker.clone())]);
        assert!(
            events::observer_method(class, "labels", &observer, std::slice::from_ref(&value))
                .unwrap()
                .is_some()
        );
        assert_eq!(
            of("$value0->slug . $value0->log", &value),
            text("Ti/marked,")
        );
        assert!(
            rust_backend::php("\\App\\Support\\Label::of($value0)", vec![value.clone()]).is_err()
        );
        assert!(rust_backend::php("$value0->mark($value1)", vec![marker, value]).is_err());
    }

    #[test]
    fn a_listener_that_stops_is_named_only_by_a_case_that_fails() {
        let value = ticket(&[("log", "")], true);
        assert!(events::after(info_of_ticket(), "deleted", &value).unwrap());
        assert_eq!(of("$value0->log", &value), text("gone,"));
        let failed = rust_backend::skipped_php("it failed");
        assert!(
            failed.contains(
                "Ticket runs PHP on deleted: App\\Observers\\TicketObserver@deleted, which stops at"
            ) && failed.contains("Shelf::clear()"),
            "{failed}"
        );
    }

    #[test]
    fn a_listener_of_the_test_hears_the_writes_made_here_and_not_the_applications() {
        assert!(events::unheard().is_ok());
        rust_backend::php(
            "\\App\\Models\\Ticket::created(function ($ticket) { $ticket->log = 'heard'; })",
            vec![],
        )
        .unwrap();
        let value = ticket(&[], true);
        events::after(info_of_ticket(), "created", &value).unwrap();
        assert_eq!(of("$value0->log", &value), text("heard"));
        let error = events::unheard().unwrap_err().to_string();
        assert!(
            error.contains("needs PHP") && error.contains("Ticket::created()"),
            "{error}"
        );
    }

    #[test]
    fn a_listener_by_the_name_of_the_event_is_one_of_the_model() {
        let listen = |event: &str| {
            let code = format!(
                "\\Illuminate\\Support\\Facades\\Event::listen('{event}', function ($ticket) {{ $ticket->log = 'named'; }})"
            );
            rust_backend::php(&code, vec![])
        };
        listen("eloquent.created: App\\Models\\Ticket").unwrap();
        let value = ticket(&[], true);
        events::after(info_of_ticket(), "created", &value).unwrap();
        assert_eq!(of("$value0->log", &value), text("named"));
        assert!(events::unheard().is_err());
        let error = listen("eloquent.created: *").unwrap_err().to_string();
        assert!(error.contains("needs PHP"), "{error}");
    }

    #[test]
    fn a_listener_after_the_commit_waits_for_the_outer_transaction() {
        let value = ticket(&[("log", "")], true);
        events::transaction(|| {
            events::transaction(|| events::after(info_of_ticket(), "updated", &value))?;
            assert_eq!(of("$value0->log", &value), text(""));
            Ok(())
        })
        .unwrap();
        assert_eq!(of("$value0->log", &value), text("late,"));
        let failed = events::transaction(|| {
            events::after(info_of_ticket(), "updated", &value)?;
            Err::<(), _>("rolled back".into())
        });
        assert!(failed.is_err());
        assert_eq!(of("$value0->log", &value), text("late,"));
    }

    #[test]
    fn a_declared_property_is_no_column() {
        let value = ticket(&[], true);
        assert_eq!(of("$value0->loud", &value), Bool(false));
        rust_backend::php(
            "(function ($ticket) { $ticket->loud = true; })($value0)",
            vec![value.clone()],
        )
        .unwrap();
        assert_eq!(
            of("[$value0->loud, $value0->isDirty()]", &value),
            of("[true, false]", &value)
        );
        // Its own setAttribute() changes this one, and doesn't run here.
        let error = rust_backend::php("$value0->marked", vec![value])
            .unwrap_err()
            .to_string();
        assert!(error.contains("needs PHP"), "{error}");
    }
}
/// The settings of a PHP without php.ini, which `-n` would give without mbstring and ctype where they are shared.
const PHP_SETTINGS: [&str; 8] = [
    "-d",
    "precision=14",
    "-d",
    "serialize_precision=-1",
    "-d",
    "date.timezone=UTC",
    "-d",
    "display_errors=1",
];

/// What PHP prints for each line that it reads.
fn php_lines(code: &str, lines: &[String]) -> Vec<String> {
    let mut php = Command::new("php")
        .args(PHP_SETTINGS)
        .args(["-r", code])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("this test runs php");
    let mut stdin = php.stdin.take().unwrap();
    let input = lines.join("\n") + "\n";
    let output = std::thread::spawn(move || php.wait_with_output().unwrap());
    std::io::Write::write_all(&mut stdin, input.as_bytes()).unwrap();
    drop(stdin);
    let output = output.join().unwrap().stdout;
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn as_json(value: &Value) -> String {
    let mut out = String::new();
    rust_backend::encode_json(value, &mut out).unwrap();
    out
}

#[test]
fn the_text_of_a_page_is_the_one_that_laravel_sees() {
    let parts = [
        "<p>",
        "</p>",
        "<br>",
        "<a href=\"a > b\">",
        "<i title='\"'>",
        "<!-- a > b -->",
        "< ",
        "a",
        "é",
        " ",
        "\t",
        "&amp;",
        "&lt;b&gt;",
        "&quot;",
        "&#039;",
        "&#x41;",
        "&nbsp;",
        "&apos;",
        "&hellip;",
        "&bogus;",
        "\n",
        "&",
        ";",
        ">",
        "&amp",
        "<b",
        "'",
    ];
    let mut random = Random(0x51f1_5e0f);
    let pages: Vec<String> = (0..4000)
        .map(|_| (0..random.below(9)).map(|_| random.pick(&parts)).collect())
        .collect();
    let expected = php_lines(
        r"while (($line = fgets(STDIN)) !== false) echo bin2hex(preg_replace('/\s+/u', ' ', trim(html_entity_decode(strip_tags(hex2bin(trim($line))), ENT_QUOTES, 'UTF-8')))), PHP_EOL;",
        &pages
            .iter()
            .map(|page| hex(page.as_bytes()))
            .collect::<Vec<_>>(),
    );
    assert_eq!(expected.len(), pages.len());
    let mut answered = 0;
    for (page, expected) in pages.iter().zip(expected) {
        if let Ok(found) = rust_backend::answers::text_of_html(page) {
            answered += 1;
            assert_eq!(hex(found.as_bytes()), expected, "{page:?}: {found:?}");
        }
    }
    assert!(answered > 3000, "{answered}");
}

#[test]
fn the_entities_of_a_page_decode_as_in_php() {
    let parts = [
        "&amp;",
        "&lt;",
        "&gt;",
        "&quot;",
        "&apos;",
        "&#039;",
        "&#x41;",
        "&#X41;",
        "&#65;",
        "&#0;",
        "&#1;",
        "&#128;",
        "&#x110000;",
        "&#13;",
        "&#9;",
        "&nbsp;",
        "&copy;",
        "&euro;",
        "&rarr;",
        "&Rarr;",
        "&thinsp;",
        "&bogus;",
        "&",
        ";",
        "#",
        "a",
        "é",
        " ",
        "&#",
        "&#x",
        "amp;",
    ];
    let mut random = Random(0x7e11_ab1e);
    let pages: Vec<String> = (0..4000)
        .map(|_| (0..random.below(7)).map(|_| random.pick(&parts)).collect())
        .collect();
    let expected = php_lines(
        "while (($line = fgets(STDIN)) !== false) echo bin2hex(html_entity_decode(hex2bin(trim($line)))), PHP_EOL;",
        &pages
            .iter()
            .map(|page| hex(page.as_bytes()))
            .collect::<Vec<_>>(),
    );
    let mut answered = 0;
    for (page, expected) in pages.iter().zip(expected) {
        if let Ok(found) = rust_backend::php("html_entity_decode($value0)", vec![text(page)]) {
            answered += 1;
            assert_eq!(found, Text(unhex(&expected)), "{page:?}");
        }
    }
    assert!(answered > 1500, "{answered}");
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn a_cursor_encodes_as_laravel_writes_it() {
    let encoded = |php: &str| rust_backend::php(php, vec![]).unwrap();
    // echo str_replace(['+', '/', '='], ['-', '_', ''], base64_encode(json_encode([...])));
    assert_eq!(
        encoded("(new \\Illuminate\\Pagination\\Cursor(['id' => 7, 'at' => 'a/é']))->encode()"),
        text("eyJpZCI6NywiYXQiOiJhXC9cdTAwZTkiLCJfcG9pbnRzVG9OZXh0SXRlbXMiOnRydWV9")
    );
    assert_eq!(
        encoded("(new \\Illuminate\\Pagination\\Cursor(['id' => 7], false))->encode()"),
        text("eyJpZCI6NywiX3BvaW50c1RvTmV4dEl0ZW1zIjpmYWxzZX0")
    );
}

#[test]
fn a_date_with_its_zone_is_a_number_of_seconds() {
    let seconds = |date: &str| rust_backend::php("strtotime($value0)", vec![text(date)]).unwrap();
    assert_eq!(seconds("2026-01-15 00:00:00 UTC"), Int(1_768_435_200));
    assert_eq!(seconds("2026-01-15 00:00:00"), Int(1_768_435_200));
    assert_eq!(seconds("2026-01-15 UTC"), Int(1_768_435_200));
    // A relative time is from the clock of the machine, wherever the test has moved its own.
    within_an_application("strtotime() of now", || {
        let run = |code: &str| rust_backend::php(code, vec![]);
        run("\\Carbon\\Carbon::setTestNow('2001-01-01 10:00:00')")?;
        for (moment, ahead) in [("now", 0), ("now UTC", 0), ("+1 hour", 3600)] {
            let apart = run(&format!("strtotime('{moment}') - (int) date('U')"))?;
            assert!(
                (ahead..ahead + 5).contains(&rust_backend::int_of(&apart)?),
                "{moment}: {apart:?}"
            );
        }
        assert!(run("strtotime('tomorrow UTC')").is_err());
        Ok(())
    });
}

#[test]
fn the_values_of_a_session_read_as_php_wrote_them() {
    let mut random = Random(0x0bad_cafe);
    let mut values = vec![
        text(""),
        text("a;b:\"c\"{}"),
        Int(-3),
        Float(0.1),
        Bool(true),
        Null,
        list![],
    ];
    for _ in 0..300 {
        let (one, other) = (random.scalar(), random.pick(&values));
        values.push(array!["one" => one, "other" => other, 7 => list![1, "é"]]);
    }
    let expected = php_lines(
        "while (($line = fgets(STDIN)) !== false) echo bin2hex(serialize(json_decode($line, true))), PHP_EOL;",
        &values.iter().map(as_json).collect::<Vec<_>>(),
    );
    assert_eq!(expected.len(), values.len());
    for (value, serialized) in values.iter().zip(expected) {
        let bytes: Vec<u8> = (0..serialized.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&serialized[at..at + 2], 16).unwrap())
            .collect();
        let read = rust_backend::answers::unserialize(&bytes);
        assert_eq!(read.as_ref().map(as_json), Some(as_json(value)));
        let written = rust_backend::answers::serialize(&read.unwrap()).unwrap();
        assert_eq!(hex(&written), serialized);
        assert!(rust_backend::answers::unserialize(&bytes[..bytes.len() - 1]).is_none());
    }
    assert!(rust_backend::answers::unserialize(b"O:8:\"stdClass\":0:{}").is_none());
}

#[test]
fn sha1_is_the_one_of_php() {
    let texts: Vec<String> = (0..200)
        .map(|length| "ab".repeat(length)[length..].to_owned())
        .collect();
    let expected = php_lines(
        "while (($line = fgets(STDIN)) !== false) echo sha1(rtrim($line)), PHP_EOL;",
        &texts,
    );
    let found: Vec<String> = texts
        .iter()
        .map(|text| hex(&rust_backend::answers::sha1(text.as_bytes())))
        .collect();
    assert_eq!(found, expected);
}

/// `Arr::sortRecursive()`, before assertJsonFragment() looks for its text.
#[test]
fn a_json_sorts_as_laravel_sorts_it() {
    let sort = "function sorted($a) { foreach ($a as &$v) if (is_array($v)) $v = sorted($v); unset($v); array_is_list($a) ? sort($a) : ksort($a); return $a; } while (($line = fgets(STDIN)) !== false) echo json_encode(sorted(json_decode($line, true))), PHP_EOL;";
    let mut random = Random(0x1234_5678);
    let words = ["b", "a", "10", "9", "", "2b", "B"];
    let mut values = Vec::new();
    for _ in 0..1500 {
        let numbers: Vec<Value> = (0..random.below(5))
            .map(|_| Int(random.below(20) as i64))
            .collect();
        let texts: Vec<Value> = (0..random.below(4))
            .map(|_| text(random.pick(&words)))
            .collect();
        let keyed = Array(
            (0..random.below(4))
                .map(|index| {
                    (
                        text(["name", "id", "a", "z"][index]),
                        Int(random.below(3) as i64),
                    )
                })
                .collect(),
        );
        values.push(array!["texts" => rust_backend::answers::list_of(texts), "numbers" => rust_backend::answers::list_of(numbers), "keyed" => list![keyed.clone(), keyed]]);
    }
    let expected = php_lines(sort, &values.iter().map(as_json).collect::<Vec<_>>());
    let mut answered = 0;
    for (value, expected) in values.iter().zip(expected) {
        // Numbers and words among texts have no order of their own: "9" < "10" < "2b" < "9".
        let Ok(sorted) = rust_backend::answers::sorted(value) else {
            continue;
        };
        answered += 1;
        // An empty array of PHP has no keys: both write [].
        assert_eq!(
            as_json(&sorted).replace("{}", "[]"),
            expected,
            "{}",
            as_json(value)
        );
    }
    assert!(answered > 700, "{answered}");
}

#[test]
fn a_fragment_of_a_json_is_found_at_any_depth() {
    let body =
        array!["data" => list![array!["id" => 7, "name" => "Ana", "tags" => list!["b", "a"]]]];
    let found = |fragment: Value| {
        let Array(fragment) = fragment else {
            panic!("a fragment is an array")
        };
        rust_backend::answers::fragments(&body, &fragment)
            .unwrap()
            .into_iter()
            .map(|(_, found)| found)
            .collect::<Vec<_>>()
    };
    assert_eq!(found(array!["name" => "Ana", "id" => 7]), [true, true]);
    assert_eq!(found(array!["tags" => list!["a", "b"]]), [true]);
    // Neither the beginning of a value nor one of another type.
    assert_eq!(found(array!["name" => "An", "id" => "7"]), [false, false]);
}

#[test]
fn a_query_reads_as_laravels_builder_writes_it() {
    for (sql, built) in [
        (
            "INSERT INTO posts (title) VALUES ($1)",
            "insert into \"posts\" (\"title\") values (?)",
        ),
        (
            "SELECT id\n  FROM tenant.posts WHERE a = 'FROM x'",
            "select \"id\" from \"tenant\".\"posts\" where \"a\" = 'FROM x'",
        ),
        ("select * from \"posts\"", "select * from \"posts\""),
        (
            "UPDATE posts SET title = $1",
            "update \"posts\" set \"title\" = ?",
        ),
        (
            "SELECT 1 FROM posts FOR UPDATE SKIP LOCKED",
            "select 1 from \"posts\" for update skip locked",
        ),
        ("DELETE FROM `posts`", "delete from \"posts\""),
        (
            "SELECT p.id FROM posts AS p WHERE p.id = CAST($1 AS uuid) AND deleted_at IS NULL FOR NO KEY UPDATE",
            "select \"p\".\"id\" from \"posts\" as \"p\" where \"p\".\"id\" = ? and \"deleted_at\" is null for no key update",
        ),
        // What is an expression of the application stays one.
        (
            "SELECT count(*), CAST(key AS text), id::text, date '2026-01-01' FROM posts ORDER BY key NULLS LAST LIMIT 10",
            "select count(*), CAST(\"key\" as text), \"id\"::text, date '2026-01-01' from \"posts\" order by \"key\" NULLS LAST limit 10",
        ),
        // The name of a literal is of no column.
        (
            "SELECT id, null::text AS output, '' AS body, title AS name FROM posts",
            "select \"id\", null::text as output, '' as body, \"title\" as \"name\" from \"posts\"",
        ),
        ("CREATE TABLE posts (id int)", "CREATE TABLE posts (id int)"),
    ] {
        assert_eq!(rust_backend::answers::as_built(sql), built);
    }
}

#[test]
fn a_row_of_a_table_is_told_by_its_cells() {
    let framed = "┌───────┬───┐\n│ Name  ┆ N │\n├───────┼───┤\n│ Ana B │ 2 │\n└───────┴───┘";
    let symfony = "+-------+---+\n| Name  | N |\n+-------+---+\n| Ana B | 2 |\n+-------+---+";
    for output in [framed, symfony] {
        let missing = |rows: Value| {
            rust_backend::answers::missing_row(output, &list!["Name", "N"], &rows).unwrap()
        };
        assert_eq!(missing(list![list!["Ana B", 2]]), None);
        assert_eq!(
            missing(list![list!["Ana", 2]]),
            Some(vec!["Ana".to_owned(), "2".to_owned()])
        );
        assert_eq!(
            missing(list![list!["Ana B"]]),
            Some(vec!["Ana B".to_owned()])
        );
    }
    // Each row once and in its order; the table can have others.
    let rows = "| N |\n+---+\n| 1 |\n| 2 |\n| 3 |";
    let missing = |rows_wanted: Value| {
        rust_backend::answers::missing_row(rows, &list!["N"], &rows_wanted).unwrap()
    };
    assert_eq!(missing(list![list![1], list![2], list![3]]), None);
    assert_eq!(missing(list![list![1], list![3]]), None);
    for wanted in [
        list![list![2], list![1], list![3]],
        list![list![1], list![2], list![3], list![3]],
    ] {
        assert!(missing(wanted).is_some());
    }
}

#[test]
fn an_exception_is_the_error_of_that_name() {
    use rust_backend::answers::is_exception;
    assert_eq!(
        is_exception(
            "app::errors::ExportFailed",
            "App\\Exceptions\\ExportFailedException"
        ),
        Some(true)
    );
    assert_eq!(
        is_exception("app::errors::ExportFailed", "RuntimeException"),
        Some(false)
    );
    // PHP throws something else in the place of an error of a crate.
    assert_eq!(
        is_exception("sqlx::Error", "Illuminate\\Database\\QueryException"),
        None
    );
}

#[test]
fn the_statuses_of_symfony_have_their_names() {
    let status = |code: &str| rust_backend::php(code, Vec::new());
    assert_eq!(
        status("\\Symfony\\Component\\HttpFoundation\\Response::HTTP_UNPROCESSABLE_ENTITY")
            .unwrap(),
        Int(422)
    );
    assert!(status("\\App\\Response::HTTP_OK").is_err());
}

#[test]
fn the_columns_of_the_cases_are_their_names_and_their_values() {
    let column = |code: &str| rust_backend::php(code, vec![]);
    let cases = "array_column(\\App\\Enums\\Status::cases(), ";
    assert_eq!(
        column(&format!("{cases}'name')")).unwrap(),
        list!["Open", "Done"]
    );
    assert_eq!(
        column(&format!("{cases}'value')")).unwrap(),
        list!["open", "done"]
    );
    assert!(column(&format!("{cases}'label')")).is_err());
    // An enum that nothing says of has no list, and not an empty one.
    let unknown = column("array_column(\\App\\Enums\\Other::cases(), 'value')");
    assert!(needs_php(&unknown.unwrap_err()));
}

#[test]
fn a_date_keeps_the_fraction_that_the_test_writes() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("Carbon::parse('2026-10-02T10:00:00.250000Z')->format('H:i:s.u')"),
        text("10:00:00.250000")
    );
    assert_eq!(
        php("Carbon::parse('2026-10-02T10:00:00Z')->toDateTimeString()"),
        text("2026-10-02 10:00:00")
    );
}

#[test]
fn a_date_is_read_in_the_timezone_that_the_test_names() {
    let php = |code: &str| rust_backend::php(code, vec![]);
    let madrid = "\\Carbon\\CarbonImmutable::parse('2026-10-28 23:30', 'Europe/Madrid')";
    assert_eq!(
        php(&format!("{madrid}->utc()")).unwrap(),
        text("2026-10-28 22:30:00")
    );
    assert_eq!(
        php("Carbon::parse('2026-07-28 23:30', 'Europe/Madrid')->utc()->toDateTimeString()")
            .unwrap(),
        text("2026-07-28 21:30:00")
    );
    assert_eq!(
        php("Carbon::parse('2026-10-28T23:30:00Z', 'Europe/Madrid')->toDateTimeString()").unwrap(),
        text("2026-10-28 23:30:00")
    );
    assert_eq!(
        php(&format!("{madrid}->toDateTimeString()")).unwrap(),
        text("2026-10-28 23:30:00")
    );
    // Its text has no place for the name of the timezone, which the next change of the clocks asks for.
    assert!(needs_php(
        &php(&format!("{madrid}->addMonths(6)")).unwrap_err()
    ));
}

#[test]
fn a_callback_reads_what_a_request_of_the_http_client_sent() {
    let read = |method: &str, url: &str, body: &str, kind: &str, key: &str| {
        let headers = array!["Content-Type" => kind];
        let request = array!["__http_request" => list![method, url, body, headers]];
        rust_backend::http_request_entry(&request, &text(key))
            .unwrap()
            .unwrap()
    };
    let form = "application/x-www-form-urlencoded";
    assert_eq!(
        read("POST", "https://a.test", "a=1&b=x%20y", form, "b"),
        text("x y")
    );
    assert_eq!(
        read(
            "POST",
            "https://a.test",
            r#"{"n":[1]}"#,
            "application/json",
            "n"
        ),
        list![1]
    );
    assert_eq!(
        read("GET", "https://a.test?q=z#top", "", "", "q"),
        text("z")
    );
    assert!(rust_backend::http_request_entry(&list!["a"], &Int(0)).is_none());

    // The names that a request of PSR-7 has for the same.
    let request = array!["__http_request" => list!["POST", "https://a.test:8080/b", "hi", array!["TTL" => "60"]]];
    let read = |code: &str| rust_backend::php(code, vec![request.clone()]).unwrap();
    assert_eq!(read("$value0->getMethod()"), text("POST"));
    assert_eq!(read("(string) $value0->getBody()"), text("hi"));
    assert_eq!(read("$value0->getHeaderLine('ttl')"), text("60"));
    assert_eq!(read("$value0->getHeaderLine('Urgency')"), text(""));
    assert_eq!(read("$value0->getUri()->getHost()"), text("a.test"));
}

#[test]
fn a_number_of_an_address_has_no_type() {
    let sent = |php: &str, method: &str, url: &str, body: &str, kind: &str| {
        let headers = array!["Content-Type" => kind];
        let request = array!["__http_request" => list![method, url, body, headers]];
        rust_backend::php(&format!("{php}\0request"), vec![request])
    };
    let url = "https://a.test?page=2&q=02&on=1&off=0&n=z";
    let address = |php: &str| sent(php, "GET", url, "", "");
    let of_several = |body: &str| address(&format!("(function () use ($request) {{ {body} }})()"));
    for (php, expected) in [
        ("$request['page'] === 3", false),
        ("$request['page'] === true", false),
        ("$request['q'] === 2", false),
        ("$request['q'] === '02'", true),
        ("$request['n'] === 'x'", false),
        ("$request['n'] === 'z'", true),
        ("$request['page'] == 2", true),
        ("in_array($request['n'], ['z'], true)", true),
        ("is_int($request['n'])", false),
        ("is_numeric($request['page'])", true),
        ("match ($request['n']) { 'x' => false, 'z' => true }", true),
    ] {
        assert_eq!(address(php).unwrap(), Bool(expected), "{php}");
    }
    for (body, expected) in [
        (
            "$page = $request['page']; $page = 2; return $page === 2;",
            true,
        ),
        ("$n = $request['n']; return $n === 'z';", true),
        (
            "$seen = false; foreach ($request->data() as $key => $value) { $seen = $seen || $key === 'n'; } return $seen;",
            true,
        ),
    ] {
        assert_eq!(of_several(body).unwrap(), Bool(expected), "{body}");
    }
    let lost = |error: Box<dyn std::error::Error>, php: &str| {
        let told = error.to_string();
        assert!(
            needs_php(&error) && told.contains("lost its type"),
            "{php}: {told}"
        );
    };
    for php in [
        "$request['page'] === 2",
        "2 === $request['page']",
        "$request['page'] === '2'",
        "$request['page'] !== 2",
        "$request['on'] === true",
        "$request['off'] === false",
        "$request['on'] === 1",
        "($request['page'] ?? null) === 2",
        "$request->data() === ['page' => 2, 'q' => '02', 'on' => 1, 'off' => 0, 'n' => 'z']",
        "match ($request['page']) { 2 => true, default => false }",
        "in_array($request['page'], [2], true)",
        "in_array('2', $request->data(), true)",
        "array_search($request['page'], ['2'], true)",
        "is_int($request['page'])",
        "is_numeric($request['on'])",
        "gettype($request['page'])",
    ] {
        lost(address(php).unwrap_err(), php);
    }
    for body in [
        "$page = $request['page']; return $page === 2;",
        "$page = $request['page']; return (fn () => $page === 2)();",
        "$data = $request->data(); return $data['page'] === 2;",
        "$data = $request->data(); $data['q'] = 1; return $data['page'] === 2;",
        "['page' => $p] = $request->data(); return $p === 2;",
        "foreach ($request->data() as $value) { return $value === 2; }",
    ] {
        lost(of_several(body).unwrap_err(), body);
    }
    let json = r#"{"page":"2"}"#;
    let typed = |php: &str| sent(php, "POST", "https://a.test", json, "application/json").unwrap();
    assert_eq!(typed("$request['page'] === 2"), Bool(false));
    assert_eq!(typed("$request['page'] === '2'"), Bool(true));
}

#[test]
fn a_matcher_that_asks_for_the_type_of_a_value_of_an_address_needs_php() {
    let run = |code: &str| {
        let headers = array!["Content-Type" => ""];
        let url = "https://a.test?page=2&on=1&n=z";
        let request = array!["__http_request" => list!["GET", url, "", headers]];
        rust_backend::php(
            &format!("(function () use ($request) {{ {code} }})()\0request"),
            vec![request],
        )
    };
    for holds in [
        "expect($request['page'])->toBeNumeric()->not->toBeNull()->not->toBe(3)->not->toBeTrue()->toBeTruthy();",
        "expect($request['n'])->toBe('z')->toBeString()->toContain('z')->not->toBeNumeric()->not->toBeInt();",
        "expect($request['page'])->not->toBeNull()->and(2)->toBe(2);",
        "expect($request['page'])->not->toBeIn([3, 4]);",
        "expect($request->data())->toHaveCount(3)->toHaveKey('page')->toHaveKey('page', 2)->toContain('z');",
    ] {
        run(holds).unwrap_or_else(|error| panic!("{holds}: {error}"));
    }
    for lost in [
        "expect($request['page'])->toBe(2);",
        "expect($request['page'])->not->toBe('2');",
        "expect($request['page'])->toBeInt();",
        "expect($request['page'])->toBeString();",
        "expect($request['page'])->toBeIn([2]);",
        "expect($request['page'])->toContain('2');",
        // is_numeric(true) is false.
        "expect($request['on'])->toBeNumeric();",
        "expect($request['on'])->toBeTrue();",
        "expect($request['page'])->toBeTruthy()->toBe(2);",
        "expect(1)->toBe(1)->and($request['page'])->toBe(2);",
        "expect($request->data())->toBe(['page' => 2, 'on' => 1, 'n' => 'z']);",
        "expect($request->data())->toContain(2);",
        "$page = $request['page']; expect($page)->toBe(2);",
    ] {
        let error = run(lost).unwrap_err();
        let told = error.to_string();
        assert!(
            needs_php(&error) && told.contains("lost its type"),
            "{lost}: {told}"
        );
    }
    // Pest refuses a number here, so the two would not say the same.
    let error = run("expect($request['page'])->not->toBeUuid();").unwrap_err();
    assert!(needs_php(&error), "{error}");
}

#[test]
fn the_first_of_a_collection_or_a_failure() {
    let first = |items: Value| rust_backend::php("collect($items)->firstOrFail()", vec![items]);
    assert_eq!(first(list!["a", "b"]).unwrap(), text("a"));
    assert!(first(list![]).is_err());
}

#[test]
fn a_row_given_to_a_function_of_a_std_class_has_properties() {
    let rows = list![array!["total" => 2, "shown" => true]];
    let php = |code: &str| rust_backend::php(code, vec![rows.clone()]).unwrap();
    assert_eq!(
        php("collect($rows)->map(fn (stdClass $row) => $row->total)->all()"),
        list![2]
    );
    assert_eq!(
        php("collect($rows)->map(fn (stdClass $row) => $row::class)->all()"),
        list!["stdClass"]
    );
    assert_eq!(php("$rows[0]->total"), Int(2));
    assert_eq!(php("collect($rows)->map->total->all()"), list![2]);
    assert_eq!(php("collect($rows)->sum->total"), Int(2));
    assert_eq!(
        php("collect($rows)->map(fn (array $row) => $row['total'])->all()"),
        list![2]
    );
}

#[test]
fn a_method_of_each_item_of_a_collection() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("collect([collect([1, 2]), collect([3])])->map->count()->all()"),
        list![2, 1]
    );
    assert_eq!(
        php("collect([collect([1, 2]), collect([])])->filter->isNotEmpty()->count()"),
        Int(1)
    );
    // With keys, as those of pluck('status', 'key').
    assert_eq!(
        php("collect(['one' => collect([1, 2]), 'two' => collect([3])])->map->count()->all()"),
        array!["one" => 2, "two" => 1]
    );
    // A row may have a column of that name.
    assert_eq!(
        php("((object) ['map' => 'of the city'])->map"),
        text("of the city")
    );
}

#[test]
fn a_ulid_has_its_length_and_is_new_each_time() {
    let is = |php: &str| rust_backend::php(php, vec![]).unwrap();
    assert_eq!(is("strlen((string) Str::ulid())"), Int(26));
    assert_eq!(is("Str::ulid() === Str::ulid()"), Bool(false));
}

fn evaluated_json(code: &str) -> std::result::Result<String, String> {
    rust_backend::evaluated(&format!("json_encode({code})"), Vec::new())
        .and_then(|json| rust_backend::string(&json))
        .map_err(|error| error.to_string())
}

#[test]
fn a_data_class_takes_and_gives_what_the_package_does() {
    let of =
        |given: &str| evaluated_json(&format!("\\App\\Data\\Limits::from({given})->toArray()"));
    // What nobody gives is null, its default, or nothing at all when it is Optional; an unknown key goes away.
    assert_eq!(
        of("['other' => 1]").unwrap(),
        r#"{"status":"open","most":null,"inner":null}"#
    );
    assert_eq!(
        of("['rate' => 2, 'name' => 7, 'most' => '5', 'status' => 'done', 'tags' => ['a']]")
            .unwrap(),
        r#"{"rate":2,"name":"7","status":"done","most":5,"tags":["a"],"inner":null}"#
    );
    assert_eq!(
        of("['inner' => ['city' => 'Lugo']]").unwrap(),
        r#"{"status":"open","most":null,"inner":{"city":"LUGO"}}"#
    );
    // What the application does with the array first, a cast that has no case for some values, and a constructor that
    // makes other objects of what it was given.
    for (given, made) in [
        (
            "['rates' => null, 'state' => 'done']",
            r#"{"state":"done"}"#,
        ),
        ("['state' => 'gone']", r#"{"state":null}"#),
        (
            "['rates' => ['a' => ['city' => 'Vigo']]]",
            r#"{"rates":{"a":{"city":"VIGO"}}}"#,
        ),
        (
            "['rates' => ['a' => ['city' => 'Vigo']], 'more' => 1]",
            r#"fails"#,
        ),
    ] {
        let found = evaluated_json(&format!("\\App\\Data\\Options::from({given})->toArray()"));
        assert_eq!(
            found.as_deref().unwrap_or("fails"),
            made,
            "{given}: {found:?}"
        );
    }
    // A default that is another data object.
    for made in ["\\App\\Data\\Place::from([])", "(new \\App\\Data\\Place())"] {
        assert_eq!(
            evaluated_json(&format!("{made}->toArray()")).unwrap(),
            r#"{"limits":{"status":"done","most":4,"inner":null}}"#
        );
    }
    // Its name outside goes before its own, and each item of a list is an object of its class.
    let mapped =
        of("['roomSize' => 1, 'room_size' => 2, 'places' => ['a' => ['city' => 'Vigo']]]").unwrap();
    assert!(
        mapped.contains(r#""size":2,"places":{"a":{"city":"VIGO"}}"#),
        "{mapped}"
    );
    let new = |code: &str| evaluated_json(&format!("(new \\App\\Data\\Limits({code}))->toArray()"));
    assert_eq!(new("1.5, most: 3").unwrap_err().contains("$name"), true,);
    assert_eq!(
        new("1, 'a', status: 'done', most: 3").unwrap(),
        r#"{"rate":1,"name":"a","status":"done","most":3,"inner":null}"#
    );
    assert!(
        !new("1, 'a', inner: ['city' => 'Vigo']")
            .unwrap_err()
            .contains("needs PHP")
    );
    assert!(
        evaluated_json("new \\App\\Data\\Strange()")
            .unwrap_err()
            .contains("needs PHP")
    );
    for refused in [
        "['rate' => null]",
        "['status' => 'gone']",
        "['most' => 'many']",
        "['inner' => []]",
    ] {
        let why = of(refused).unwrap_err();
        assert!(!why.contains("needs PHP"), "{refused}: {why}");
    }
    assert!(
        evaluated_json("\\App\\Data\\Strange::from([])")
            .unwrap_err()
            .contains("needs PHP")
    );
    assert!(
        evaluated_json("\\App\\Data\\Inner::from(['city' => 'a'])->toArray()")
            .unwrap_err()
            .contains("needs PHP")
    );
    assert_eq!(
        evaluated_json(
            "\\App\\Data\\Limits::from([])->rate instanceof \\Spatie\\LaravelData\\Optional"
        )
        .unwrap(),
        "true"
    );
    // A method of the class itself is one of its helpers, and needs PHP without one.
    let asked = |method: &str| {
        evaluated_json(&format!(
            "(new \\App\\Data\\Limits(1, 'a', most: 3))->{method}(4)"
        ))
    };
    assert_eq!(asked("twice").unwrap(), "8");
    assert!(asked("thrice").unwrap_err().contains("needs PHP"));
}

#[test]
fn faker_gives_what_its_arguments_ask_for() {
    within_an_application("values of Faker", || {
        for _ in 0..200 {
            for (code, expected) in [
                ("count(fake()->words(4))", "4"),
                ("is_string(fake()->words(2, true))", "true"),
                ("strlen(fake()->text(20)) <= 20", "true"),
                (
                    "preg_match('/^[XYZ][0-9]{7}[A-J]$/', $this->faker->regexify('[XYZ][0-9]{7}[A-J]'))",
                    "1",
                ),
                (
                    "preg_match('/^(ab|c){2,3}\\d?$/', fake()->regexify('(ab|c){2,3}\\d?'))",
                    "1",
                ),
                (
                    "\\Faker\\Factory::create('es_ES')->randomFloat(2, 1, 3) <= 3",
                    "true",
                ),
                ("strlen((string) fake()->randomNumber(9, true))", "9"),
                (
                    "in_array(fake()->randomElement(['a', 'b']), ['a', 'b'], true)",
                    "true",
                ),
                (
                    "count(array_unique(fake()->randomElements(['a', 'b', 'c'], 3)))",
                    "3",
                ),
                ("strlen(fake()->iban('ES'))", "24"),
                ("preg_match('/^\\d\\d:\\d\\d$/', fake()->time('H:i'))", "1"),
                (
                    "preg_match('#^\\d\\d/\\d\\d/\\d{4}$#', fake()->date('d/m/Y'))",
                    "1",
                ),
                (
                    "preg_match('/^\\d{4}-\\d\\d-\\d\\d \\d\\d:\\d\\d:\\d\\d$/', fake()->date() . ' ' . fake()->time())",
                    "1",
                ),
            ] {
                assert_eq!(evaluated_json(code), Ok(expected.to_owned()), "{code}");
            }
        }
        for code in ["fake()->date('jS')", "fake()->time('H:i', 'now')"] {
            let why = evaluated_json(code).unwrap_err();
            assert!(why.contains("needs PHP"), "{code}: {why}");
        }
        Ok(())
    });
}

#[test]
fn a_class_of_the_application_is_not_the_facade_of_its_name() {
    use rust_backend::facade;
    assert_eq!(
        facade("Illuminate\\Support\\Facades\\Notification"),
        "Notification"
    );
    assert_eq!(facade("\\Notification"), "Notification");
    assert_eq!(
        facade("\\App\\Models\\Misc\\Notification"),
        "App\\Models\\Misc\\Notification"
    );
}

#[test]
fn a_double_is_an_object_until_somebody_has_to_call_it() {
    let run =
        |code: &str| rust_backend::evaluated(code, Vec::new()).map_err(|error| error.to_string());
    for made in [
        "\\Mockery::mock('App\\Services\\Mailer')->shouldReceive('send')->with(\\Mockery::any())->andReturn(true)",
        "\\Mockery::spy('App\\Services\\Mailer', fn ($mock) => $mock->shouldReceive('send')->andReturnNull())->shouldNotHaveReceived('send')",
        "\\Mockery::mock('App\\Services\\Mailer')->shouldReceive('send')->never()",
        "\\Mockery::close()",
        "mockTarget(\\Mockery::mock('App\\Services\\Mailer')->shouldReceive('send'))->shouldReceive('queue')",
    ] {
        run(made).unwrap();
    }
    let why =
        run("\\Mockery::spy('App\\Services\\Mailer')->shouldHaveReceived('send')").unwrap_err();
    assert!(why.contains("needs PHP"), "{why}");
    // One that expects a call gets it before the end, and one that nobody could call has no place in the application.
    for expects in [
        "->shouldReceive('send')->once()",
        "->expects('send')",
        "->shouldReceive('send')->atLeast()->once()",
    ] {
        run(&format!(
            "\\Mockery::mock('App\\Services\\Mailer'){expects}"
        ))
        .unwrap();
        let why = run("\\Mockery::close()").unwrap_err();
        assert!(why.contains("needs PHP"), "{expects}: {why}");
        assert!(why.contains("Method send() should be called"), "{why}");
        run(&format!(
            "(function () {{ $mailer = \\Mockery::mock('App\\Services\\Mailer'); $mailer{expects}->andReturn(3); return $mailer->send('a'); }})()"
        ))
        .map(|answer| assert_eq!(answer, Int(3)))
        .unwrap();
        run("\\Mockery::close()").unwrap();
    }
    // What a double of a disk throws, with the message of Flysystem.
    for (thrown, message) in [
        (
            "\\League\\Flysystem\\UnableToCheckExistence::forLocation('a/b.png')",
            "Unable to check existence for: a/b.png",
        ),
        (
            "\\League\\Flysystem\\UnableToListContents::atLocation('a', false, new \\RuntimeException('disk down'))",
            "Unable to list contents for 'a', shallow listing\n\nReason: disk down",
        ),
    ] {
        let caught = run(&format!(
            "(function () {{ $disk = \\Mockery::mock(); $disk->shouldReceive('files')->andThrow({thrown}); try {{ $disk->files(); }} catch (\\LogicException $e) {{ return 1; }} catch (\\RuntimeException $e) {{ return $e->getMessage(); }} }})()"
        ))
        .unwrap();
        assert_eq!(caught, Value::Text(message.into()));
        run("\\Mockery::close()").unwrap();
    }
    // The second call of one that expects a single one fails the case, without PHP.
    run("(function () { $mailer = \\Mockery::mock('App\\Services\\Mailer'); $mailer->shouldReceive('send')->once(); $mailer->send(); $mailer->send(); })()")
        .unwrap();
    let why = run("\\Mockery::close()").unwrap_err();
    assert!(!why.contains("needs PHP"), "{why}");
    assert!(why.contains("but called 2 times"), "{why}");
    // The project says where the application in Rust takes this one, and gets the object itself.
    let told = run("$this->instance('App\\Services\\Parcel', new \\App\\Services\\Parcel(2))")
        .unwrap_err();
    assert!(
        told.contains("the parcel reached the application"),
        "{told}"
    );
    // The application doesn't have it, so nothing may enter it from then on.
    rust_backend::doubles::unbound().unwrap();
    run("$this->mock('App\\Services\\Mailer')").unwrap();
    assert!(
        rust_backend::events::unheard()
            .unwrap_err()
            .to_string()
            .contains("the double of Mailer")
    );
}

#[test]
fn a_double_that_the_application_has_no_place_for_yet_needs_no_php() {
    let run = |code: &str| rust_backend::php(code, vec![]).map(|_| ());
    // It does what this one does.
    run("$this->instance('App\\Services\\Ferry', new \\App\\Services\\Parcel(1))").unwrap();
    rust_backend::doubles::unbound().unwrap();
    assert_eq!(rust_backend::skipped_php("it failed"), "");
    run("$this->instance('App\\Services\\Ferry', new \\App\\Services\\Parcel(3))").unwrap();
    rust_backend::doubles::unbound().unwrap();
    assert_eq!(
        rust_backend::skipped_php("it failed"),
        "the application in Rust lacks a place for a Ferry of 3; then it failed: "
    );
    // What needs PHP anyway says only that.
    assert_eq!(rust_backend::skipped_php("needs PHP (it)"), "");
}

#[test]
fn a_double_answers_what_the_test_says_and_counts_its_calls() {
    let php = |code: &str, with: Vec<Value>| rust_backend::php(code, with);
    let double = php("\\Mockery::mock('App\\Services\\Mailer')", vec![]).unwrap();
    for expects in [
        "$mock->shouldReceive('send')->with('a', \\Mockery::on(fn ($size) => $size > 2))->twice()->andReturn('first', 'second')\0mock",
        "$mock->shouldReceive('send')->with('fails', \\Mockery::any())->andThrow(new \\RuntimeException('no mail'))\0mock",
    ] {
        php(expects, vec![double.clone()]).unwrap();
    }
    let send = |to: &str, size: i64| {
        rust_backend::doubles::call(&double, "send", &[Value::Text(to.into()), Value::Int(size)])
    };
    let said = |answer: Result<Value>| match answer {
        Ok(value) => rust_backend::string(&value).unwrap(),
        // An exception says its class when printed, and its message apart.
        Err(why) => match why.downcast_ref::<ServiceException>() {
            Some(thrown) => rust_backend::string(&thrown.message).unwrap(),
            None => why.to_string(),
        },
    };
    assert_eq!(said(send("a", 3)), "first");
    assert_eq!(said(send("a", 4)), "second");
    assert_eq!(said(send("fails", 1)), "no mail");
    assert!(said(send("a", 1)).contains("No matching handler found"));
    rust_backend::doubles::verify().unwrap();
    php(
        "$mock->shouldReceive('send')->once()\0mock",
        vec![double.clone()],
    )
    .unwrap();
    said(send("a", 3));
    said(send("a", 3));
    let why = rust_backend::doubles::verify().unwrap_err().to_string();
    assert!(why.contains("called 2 times"), "{why}");
    // One of byDefault() counts for nothing once the method has another.
    for expects in [
        "$mock->shouldReceive('close')->once()->byDefault()\0mock",
        "$mock->shouldReceive('close')->never()\0mock",
        "$mock->shouldReceive('send')\0mock",
    ] {
        php(expects, vec![double.clone()]).unwrap();
    }
    said(send("a", 3));
    rust_backend::doubles::verify().unwrap();
    php(
        "$mock->shouldReceive('close')->once()->byDefault()\0mock",
        vec![double.clone()],
    )
    .unwrap();
    assert!(rust_backend::doubles::verify().is_err());
    // Each of several methods has its own calls and answers.
    let call = |name: &str| said(rust_backend::doubles::call(&double, name, &[]));
    php(
        "$mock->shouldReceive('open', 'shut')->twice()->andReturn(1, 2)\0mock",
        vec![double.clone()],
    )
    .unwrap();
    assert_eq!(
        [call("open"), call("open"), call("shut"), call("shut")],
        ["1", "2", "1", "2"]
    );
    rust_backend::doubles::verify().unwrap();
    php(
        "$mock->shouldReceive('open', 'shut')->once()\0mock",
        vec![double.clone()],
    )
    .unwrap();
    call("open");
    let why = rust_backend::doubles::verify().unwrap_err().to_string();
    assert!(why.contains("shut()"), "{why}");
}

/// The answers are those of Mockery 1.6.
#[test]
fn a_double_compares_its_arguments_as_mockery_does() {
    for (asked, given, fits) in [
        ("['a' => 1]", "['a' => '1']", true),
        ("'1'", "1", true),
        ("['a' => 1]", "['a' => 2]", false),
        ("null", "(object) []", false),
        ("[]", "(object) []", false),
        ("(object) ['a' => 1]", "(object) ['a' => 1]", false),
        ("'stdClass'", "(object) []", true),
        ("\\Mockery::notAnyOf(1, 2)", "'2'", false),
        ("\\Mockery::type('numeric')", "'5'", true),
        ("\\Mockery::type('numeric')", "'x'", false),
        ("\\Mockery::type('scalar')", "'x'", true),
        ("\\Mockery::type('iterable')", "[1]", true),
        ("\\Mockery::type('countable')", "[1]", true),
        ("\\Mockery::type('object')", "(object) []", true),
        ("\\Mockery::type('object')", "1", false),
        ("\\Mockery::type('boolean')", "true", false),
        (
            "\\Mockery::subset(['u' => ['id' => 1]])",
            "['u' => ['id' => 1, 'n' => 2], 'z' => 3]",
            true,
        ),
        (
            "\\Mockery::subset(['u' => ['id' => 1]])",
            "['u' => ['id' => '1']]",
            false,
        ),
        (
            "\\Mockery::subset(['u' => ['id' => 1]], false)",
            "['u' => ['id' => '1']]",
            true,
        ),
        ("\\Mockery::subset(['a' => null])", "['a' => 0]", false),
        ("\\Mockery::subset(['a' => null])", "[]", false),
        ("\\Mockery::subset([])", "[1]", true),
        ("\\Mockery::subset([])", "5", false),
    ] {
        let code = format!(
            "(function () {{ $mock = \\Mockery::mock(); $mock->shouldReceive('send')->with({asked})->andReturn('taken'); return $mock->send({given}); }})()"
        );
        let answer = rust_backend::php(&code, vec![]);
        assert_eq!(answer.is_ok(), fits, "{asked} {given}: {answer:?}");
        if let Err(error) = answer {
            let thrown = error.downcast_ref::<ServiceException>();
            assert!(thrown.is_some(), "{asked} {given}: {error}");
        }
    }
}

#[test]
fn two_objects_are_equal_with_one_class_and_the_same_properties() {
    let php = |code: &str| rust_backend::php(code, vec![]).map_err(|error| error.to_string());
    for (code, expected) in [
        ("(object) ['a' => 1] == (object) ['a' => '1']", true),
        ("(object) ['a' => 1] === (object) ['a' => 1]", false),
        ("(object) ['a' => 1] == (object) ['a' => 2]", false),
        ("[(object) ['a' => 1]] == [(object) ['a' => 1]]", true),
        ("(object) ['a' => 1] != (object) ['a' => 1, 'b' => 2]", true),
        (
            "new \\App\\Services\\Parcel(2) == (object) ['weight' => 2]",
            false,
        ),
        (
            "new \\App\\Services\\Parcel(2) == new \\App\\Services\\Parcel(2)",
            true,
        ),
    ] {
        assert_eq!(php(code), Ok(Bool(expected)), "{code}");
    }
}

#[test]
fn the_container_gives_the_services_that_have_a_helper() {
    let run =
        |code: &str| rust_backend::evaluated(code, Vec::new()).map_err(|error| error.to_string());
    assert!(matches!(
        run("resolve(\\App\\Services\\Rates::class)->twice(21)"),
        Ok(Value::Int(42))
    ));
    for lacks in [
        "resolve(\\App\\Services\\Rates::class)->half(21)",
        "resolve(\\App\\Services\\Rate::class)",
    ] {
        let error = run(lacks).unwrap_err();
        assert!(
            error.contains("the application in Rust lacks the "),
            "{lacks}: {error}"
        );
    }
}

#[test]
fn carbon_makes_the_days_that_exist() {
    // The time that it is now is the application's.
    let app = laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(app.scope(async || {
    let run =
        |code: &str| rust_backend::evaluated(code, Vec::new()).map_err(|error| error.to_string());
    for (code, expected) in [
        (
            "\\Carbon\\Carbon::createFromDate(2024, 2, 29)->startOfDay()->toDateTimeString()",
            "2024-02-29 00:00:00",
        ),
        (
            "\\Carbon\\Carbon::createFromDate(2024, 3, 1)->subDay()->endOfDay()->toDateTimeString()",
            "2024-02-29 23:59:59",
        ),
        (
            "\\Carbon\\Carbon::createFromDate(2024, 2, 29)->setTime(9, 30, 0, 0)->toIsoString()",
            "2024-02-29T09:30:00.000000Z",
        ),
    ] {
        assert_eq!(run(code).unwrap(), text(expected), "{code}");
    }
    assert!(matches!(
        run("\\Carbon\\Carbon::yesterday()->diffInDays(\\Carbon\\Carbon::tomorrow()) == 2"),
        Ok(Value::Bool(true))
    ));
    assert!(run("\\Carbon\\Carbon::createFromDate(2023, 2, 29)").is_err());
    }));
}

#[test]
fn an_exception_of_symfony_has_its_status_apart_from_its_message() {
    let run =
        |code: &str| rust_backend::evaluated(code, Vec::new()).map_err(|error| error.to_string());
    // What PHP gives for each of them.
    for (made, message, status, headers) in [
        ("HttpException(422, 'No.')", "No.", 422, "[]"),
        (
            "HttpException(503, 'No.', null, ['X-A' => '1'], 7)",
            "No.",
            503,
            r#"{"X-A":"1"}"#,
        ),
        ("HttpException(404)", "", 404, "[]"),
        ("NotFoundHttpException('Gone.')", "Gone.", 404, "[]"),
        (
            "TooManyRequestsHttpException(60, 'Wait.')",
            "Wait.",
            429,
            r#"{"Retry-After":60}"#,
        ),
        ("TooManyRequestsHttpException()", "", 429, "[]"),
        (
            "MethodNotAllowedHttpException(['get', 'post'], 'No.')",
            "No.",
            405,
            r#"{"Allow":"GET, POST"}"#,
        ),
        (
            "UnauthorizedHttpException('Basic', 'Who?')",
            "Who?",
            401,
            r#"{"WWW-Authenticate":"Basic"}"#,
        ),
    ] {
        let made = format!("new \\Symfony\\Component\\HttpKernel\\Exception\\{made}");
        for got in [
            format!(
                "(function () {{ $e = {made}; return [$e->getMessage(), $e->getStatusCode(), json_encode($e->getHeaders())]; }})()"
            ),
            format!(
                "(function () {{ try {{ throw {made}; }} catch (\\Exception $e) {{ return [$e->getMessage(), $e->getStatusCode(), json_encode($e->getHeaders())]; }} }})()"
            ),
        ] {
            let expected = run(&format!("['{message}', {status}, '{headers}']")).unwrap();
            assert_eq!(run(&got).unwrap(), expected, "{got}");
        }
    }
}

#[test]
fn carbon_creates_a_date_of_its_parts() {
    // One that is null is that of now, which is the application's.
    let app = laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(app.scope(async || {
        let run = |code: &str| {
            rust_backend::evaluated(code, Vec::new()).map_err(|error| error.to_string())
        };
        // As Carbon answers with these on PHP.
        for (parts, expected) in [
            ("2026", "2026-01-01 00:00:00"),
            ("2026, 6, 15, 12", "2026-06-15 12:00:00"),
            ("2026, '3', 1", "2026-03-01 00:00:00"),
            ("2023, 2, 29", "2023-03-01 00:00:00"),
            ("2024, 2, 29", "2024-02-29 00:00:00"),
            ("2026, 13, 1", "2027-01-01 00:00:00"),
            ("2026, 0, 1", "2025-12-01 00:00:00"),
            ("2026, 1, 0", "2025-12-31 00:00:00"),
            ("2026, 1, 1, 25, 61, 61", "2026-01-02 02:02:01"),
            ("2026, 99, 99", "2034-06-07 00:00:00"),
            ("20, 9, 15", "0020-09-15 00:00:00"),
            ("'2026-03-04'", "2026-03-04 00:00:00"),
        ] {
            let code = format!("\\Carbon\\Carbon::create({parts})->toDateTimeString()");
            assert_eq!(run(&code).unwrap(), text(expected), "{code}");
        }
        for same in [
            "\\Carbon\\Carbon::create(null, null, 1)->toDateTimeString() === now()->startOfMonth()->toDateTimeString()",
            "\\Carbon\\CarbonImmutable::create(2026, 1, 31)->addMonthsNoOverflow(1)->day === 28",
        ] {
            assert!(matches!(run(same), Ok(Value::Bool(true))), "{same}");
        }
        // Carbon refuses the first two; the others have no place in the text of a date.
        for other in ["2026, 100, 1", "2026, -1, 1", "", "2026, 1, 1, 0, 0, 59.5", "2026, 1, 1, 0, 0, 0, 'Asia/Tokyo'"] {
            let said = run(&format!("\\Carbon\\Carbon::create({other})")).unwrap_err();
            assert!(said.contains("needs PHP"), "{other}: {said}");
        }
    }));
}

#[test]
fn reflection_reads_a_property_of_an_object_and_no_declaration() {
    let job = rust_backend::object("App\\Jobs\\Send", vec![("event".into(), text("sent"))]);
    let run = |code: &str| {
        rust_backend::evaluated(code, vec![job.clone()]).map_err(|error| error.to_string())
    };
    for reads in [
        "(new \\ReflectionProperty($job, 'event'))->getValue($job)",
        "(new \\ReflectionClass($job))->getProperty('event')->getValue($job)",
    ] {
        assert_eq!(run(reads).unwrap(), text("sent"), "{reads}");
    }
    for asks in [
        "(new \\ReflectionProperty($job, 'absent'))->getValue($job)",
        "new \\ReflectionProperty('App\\Jobs\\Send', 'event')",
        "(new \\ReflectionClass($job))->getMethods()",
    ] {
        let error = run(asks).unwrap_err();
        assert!(error.contains("needs PHP"), "{asks}: {error}");
    }
}

#[test]
fn a_cast_of_a_data_class_is_of_php_when_it_has_a_value() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    for given in ["[]", "['kinds' => null]"] {
        let code = format!("\\App\\Data\\Systems::from({given})->toArray() === ['kinds' => null]");
        assert_eq!(run(&code).unwrap(), Value::Bool(true), "{code}");
    }
    for code in [
        "\\App\\Data\\Systems::from(['kinds' => ['a']])",
        "(new \\App\\Data\\Systems(['a']))->toArray()",
    ] {
        let error = run(code).unwrap_err().to_string();
        assert!(
            error.contains("needs PHP (the data class Systems has a cast in kinds)"),
            "{error}"
        );
    }
    assert_eq!(
        run("(new \\App\\Data\\Systems(['a']))->kinds === ['a']").unwrap(),
        Value::Bool(true)
    );
}

#[test]
fn a_null_for_a_parameter_that_takes_none_is_a_type_error() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    let caught = "try { $asked(null); } catch (\\TypeError) { return 'thrown'; }";
    assert_eq!(
        run(&format!(
            "(function () {{ $asked = function (string $key) {{ return $key; }}; {caught} }})()"
        ))
        .unwrap(),
        Value::from("thrown")
    );
    assert_eq!(
        run("(fn (?string $key) => $key)(null)").unwrap(),
        Value::Null
    );
    assert_eq!(
        run("(fn (string $key) => $key)(3)").unwrap(),
        Value::from("3")
    );
    let error = run("(fn (array $key) => $key)('x')").unwrap_err();
    assert!(error.to_string().contains("TypeError"), "{error}");
}

#[test]
fn carbon_says_whether_its_clock_is_stopped() {
    within_an_application("a stopped clock", || {
        let run = |code: &str| rust_backend::php(code, vec![]);
        assert_eq!(run("Carbon::hasTestNow()")?, Value::Bool(false));
        run("Carbon::setTestNow('2026-03-15 10:20:30')")?;
        assert_eq!(run("Carbon::hasTestNow()")?, Value::Bool(true));
        run("Carbon::setTestNow()")?;
        assert_eq!(run("Carbon::hasTestNow()")?, Value::Bool(false));
        Ok(())
    });
}

#[test]
fn rescue_gives_something_else_for_what_a_function_throws() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    let caught = |rest: &str| {
        run(&format!(
            "rescue(fn () => throw new \\RuntimeException('no'){rest})"
        ))
    };
    assert_eq!(run("rescue(fn () => 2, 3)").unwrap(), Value::Int(2));
    assert_eq!(caught(", null, false").unwrap(), Value::Null);
    assert_eq!(caught(", 3, false").unwrap(), Value::Int(3));
    assert_eq!(
        caught(", fn ($thrown) => $thrown->getMessage(), fn ($thrown) => $thrown === null")
            .unwrap(),
        text("no")
    );
    // The application writes a report, or not, and only it knows.
    assert!(caught("").unwrap_err().to_string().contains("needs PHP"));
}

#[test]
fn what_is_missing_before_a_double_question_mark_is_null() {
    let run = |code: &str, args: Vec<Value>| {
        rust_backend::evaluated(code, args).map_err(|error| error.to_string())
    };
    for code in [
        "$claim->id ?? 'none'",
        "$claim->owner->id ?? 'none'",
        "$claim['id']['name'] ?? 'none'",
        "$claim->rows['id'] ?? 'none'",
        "$this->unknown ?? $claim ?? 'none'",
    ] {
        assert_eq!(
            run(code, vec![Value::Null]).unwrap(),
            text("none"),
            "{code}"
        );
    }
    let job = rust_backend::object("App\\Jobs\\Send", vec![("event".into(), text("sent"))]);
    assert_eq!(
        run("$job->event ?? 'none'", vec![job.clone()]).unwrap(),
        text("sent")
    );
    assert_eq!(
        run("(fn () => $job)()->event ?? 'none'", vec![job]).unwrap(),
        text("sent")
    );
    // Without `??`, a property of null is what Laravel throws, and a method of it what PHP throws.
    for (code, class, message) in [
        (
            "$claim->id",
            "ErrorException",
            "Attempt to read property \"id\" on null",
        ),
        (
            "$claim->copy()->addDays(2)",
            "Error",
            "Call to a member function copy() on null",
        ),
        (
            "$claim->id = 2",
            "Error",
            "Attempt to assign property \"id\" on null",
        ),
    ] {
        let caught = format!(
            "(function ($claim) {{ try {{ {code}; }} catch (\\Throwable $thrown) {{ return [$thrown::class, $thrown->getMessage()]; }} }})($claim)"
        );
        assert_eq!(
            run(&caught, vec![Value::Null]).unwrap(),
            list![text(class), text(message)],
            "{code}"
        );
        assert!(
            !run(code, vec![Value::Null])
                .unwrap_err()
                .contains("needs PHP"),
            "{code}"
        );
    }
}

#[test]
fn a_class_that_the_step_names_as_it_runs_is_made_and_thrown() {
    let php = |code: &str| rust_backend::php(code, vec![]);
    assert_eq!(
        php("(function ($class) { return (new $class('tray'))->add('a', 2)->shown(); })('Tests\\Support\\Basket')")
            .unwrap(),
        text("tray:a,a")
    );
    assert_eq!(
        php("(new ('Tests\\Support\\Bas' . 'ket'))->shown()").unwrap(),
        text("basket:")
    );
    assert_eq!(php("throw_if(0, 'never')").unwrap(), Int(0));
    assert_eq!(php("throw_unless('yes', 'never')").unwrap(), text("yes"));
    for code in [
        "throw_if(true, 'too late')",
        "throw_unless(false, 'RuntimeException', 'too late')",
        "throw_if(1, new \\RuntimeException('too late'))",
    ] {
        let error = php(code).unwrap_err();
        let thrown = error.downcast_ref::<ServiceException>().expect(code);
        assert_eq!(thrown.message, text("too late"), "{code}");
    }
    assert_eq!(
        php("(function () { try { throw new \\Illuminate\\Database\\QueryException('pgsql', 'select * from t where a = ? and b = ?', ['x', 5], new \\RuntimeException('gone')); } catch (\\PDOException $error) { return $error->getMessage(); } })()")
            .unwrap(),
        text("gone (Connection: pgsql, SQL: select * from t where a = x and b = 5)")
    );
}

#[test]
fn a_date_of_another_timezone_tells_its_moment() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    // One in summer time and one in winter time.
    for (written, moment) in [
        ("2026-07-01 09:00", "2026-07-01T07:00:00+00:00"),
        ("2026-01-15 09:00", "2026-01-15T08:00:00+00:00"),
    ] {
        assert_eq!(
            php(&format!(
                "Carbon::parse('{written}', 'Europe/Madrid')->utc()->toIso8601String()"
            )),
            text(moment)
        );
    }
}

/// As Carbon moves them. Only a timezone that changes its clocks needs more than the offset.
#[test]
fn a_date_of_a_fixed_offset_moves() {
    let php = |code: &str| rust_backend::php(code, vec![]);
    let date = "Carbon::parse('2026-07-01T09:00:00+02:00')";
    for (code, moved) in [
        (
            format!("{date}->subHours(30)->toIso8601String()"),
            "2026-06-30T03:00:00+02:00",
        ),
        (
            format!("{date}->subWeek()->toIso8601String()"),
            "2026-06-24T09:00:00+02:00",
        ),
        (
            format!("{date}->addMinutes(90)->utc()->toDateTimeString()"),
            "2026-07-01 08:30:00",
        ),
        (
            format!(
                "(function () {{ $day = {date}; $day->subDays(3); return $day->toIso8601String(); }})()"
            ),
            "2026-06-28T09:00:00+02:00",
        ),
    ] {
        assert_eq!(php(&code).unwrap(), text(moved), "{code}");
    }
    assert!(needs_php(&php(&format!("{date}->addMonth()")).unwrap_err()));
    php("Carbon::parse('2026-10-24 12:00', 'Europe/Madrid')").unwrap();
    assert!(needs_php(
        &php(&format!("{date}->subHours(30)")).unwrap_err()
    ));
}

#[test]
fn a_null_that_keys_a_plucked_value_is_the_empty_key() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("collect([['a' => 1, 'b' => null], ['a' => 2, 'b' => 'x']])->pluck('a', 'b')->all()"),
        php("['' => 1, 'x' => 2]")
    );
}

/// The application in Rust has the same words for any connection that a fake fails.
#[test]
fn an_error_has_the_reason_of_the_connection_that_failed() {
    let says = |reason: &str| {
        text("Rates: the connection failed (faked).").check("toContain", &text(reason))
    };
    let fails = |reason: &str| {
        let reason = Some(reason.as_bytes().to_vec());
        connection_failures().lock().unwrap().push(reason);
    };
    assert!(!says("no route").unwrap());
    fails("no route");
    fails("no route");
    assert!(says("Rates: no route.").unwrap());
    assert!(!says("too slow").unwrap());
    fails("too slow");
    assert!(says("Rates").unwrap());
    let why = says("too slow").unwrap_err().to_string();
    assert!(why.contains("needs PHP"), "{why}");
}

/// A case within an application that has nothing of its own, as the fakes of the framework need one.
fn within_an_application(name: &'static str, case: fn() -> Result<()>) {
    let application = |_: &[(String, Value)]| {
        laravel::Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .create()
    };
    rust_backend::run(name, application, &[], case);
}

#[test]
fn the_application_tells_what_it_slept_after_sleep_fake() {
    within_an_application("what it slept", || {
        let php = |code: &str| rust_backend::php(code, vec![]);
        php("Sleep::fake()")?;
        php("Sleep::assertNeverSlept()")?;
        rust_backend::wait(laravel::task::sleep(std::time::Duration::from_millis(1500)));
        php("Sleep::assertSleptTimes(1)")?;
        php("Sleep::assertSlept(fn ($slept) => $slept->totalMilliseconds === 1500.0)")?;
        assert!(php("Sleep::assertNeverSlept()").is_err());
        assert!(php("Sleep::assertSlept(fn ($slept) => $slept->totalSeconds > 2)").is_err());
        Ok(())
    });
}

#[test]
fn a_method_is_a_function_that_a_collection_takes() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("array_map(collect([3, 4])->get(...), [1, 0])"),
        list![4, 3]
    );
    assert_eq!(
        php("array_map(Carbon::parse(...), ['2026-01-02'])[0]->toDateString()"),
        text("2026-01-02")
    );
}

#[test]
fn a_collection_ensures_what_its_items_are() {
    let ensured = |code: &str| rust_backend::php(code, vec![]);
    assert_eq!(
        ensured("collect(['a'])->ensure('string')->all()").unwrap(),
        list!["a"]
    );
    assert_eq!(
        ensured("collect(['a', 1])->ensure(['string', 'int'])->count()").unwrap(),
        Int(2)
    );
    assert!(ensured("collect(['a', 1])->ensure('string')").is_err());
}

#[test]
fn the_entry_that_a_key_or_its_parts_lead_to() {
    let subject = array!["a.b" => 1, "a" => array!["b" => 2, "c" => 3], "none" => Null];
    assert_eq!(subject.at_key(b"a.b"), Some(&Int(1)));
    assert_eq!(subject.at_key(b"a.c"), Some(&Int(3)));
    assert_eq!(subject.at_key(b"none"), Some(&Null));
    assert_eq!(subject.at_key(b"a.missing"), None);
    let missing = vec![subject, text("toHaveKeyWith"), list!["missing", Null]];
    assert_eq!(rust_backend::step(21, missing).unwrap(), Bool(false));
}

#[test]
fn an_array_object_is_the_same_one_for_all_that_have_it() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("(function () {
            $seen = new ArrayObject;
            $hear = function (string $word) use ($seen): void { $seen[] = $word; };
            $hear('a');
            $hear('b');
            $seen['key'] = 'c';
            $before = $seen->exchangeArray(['d']);
            $seen->append('e');
            return [$before, $seen[0], $seen[9] ?? null, count($seen), $seen->getArrayCopy()];
        })()"),
        list![
            array![0 => "a", 1 => "b", "key" => "c"],
            "d",
            Null,
            2,
            list!["d", "e"]
        ]
    );
}

/// A 404 tells nothing about a request that no route of the application in Rust takes.
#[test]
fn a_route_of_laravel_rust_takes_the_paths_that_it_answers() {
    for (pattern, path, wanted) in [
        ("/", "/", true),
        ("/posts/{id}", "/posts/7", true),
        ("/posts/{id}", "/posts", false),
        ("/posts/{id}", "/posts/7/restore", false),
        ("/posts/post-{id}", "/posts/post-7", true),
        ("/posts/post-{id}", "/posts/post-", false),
        ("/reports/{id}.pdf", "/reports/7.pdf", true),
        ("/reports/{id}.pdf", "/reports/7.csv", false),
        ("/reports/{id}.pdf", "/reports/.pdf", false),
        ("/files/{*path}", "/files/a/b", true),
        ("/files/{*path}", "/files", false),
        ("/pages/{page?}", "/pages", true),
        ("/pages/{page?}", "/pages/2", true),
        ("/{{raw}}", "/{raw}", true),
        ("/api/{fallback}", "/api/posts", false),
        ("{fallback}", "/posts", false),
    ] {
        assert_eq!(
            rust_backend::takes(pattern, path),
            wanted,
            "{pattern} and {path}"
        );
    }
}

/// `Arr::array()` and the others of one type give what `Arr::get()` finds, and PHP throws at another type.
#[test]
fn arr_gives_a_value_of_the_type_that_is_asked() {
    let evaluated = |code: &str| evaluated_json(&format!("\\Illuminate\\Support\\Arr::{code}"));
    assert_eq!(
        evaluated("array(['a' => ['b' => [1, 2]]], 'a.b')").as_deref(),
        Ok("[1,2]")
    );
    assert_eq!(
        evaluated("string(['a' => 'x'], 'a')").as_deref(),
        Ok("\"x\"")
    );
    assert_eq!(evaluated("integer(['a' => 1], 'b', 7)").as_deref(), Ok("7"));
    assert_eq!(
        evaluated("boolean(['a' => false], 'a')").as_deref(),
        Ok("false")
    );
    assert!(evaluated("array(['a' => 'x'], 'a')").is_err());
    assert!(evaluated("integer(['a' => '1'], 'a')").is_err());
}

#[test]
fn an_address_is_written_as_a_browser_does() {
    for (given, written) in [
        ("/a?kind=two words", "/a?kind=two%20words"),
        ("/a?filter[name]=á%20b", "/a?filter[name]=%C3%A1%20b"),
        ("https://a.test/x#top", "https://a.test/x#top"),
    ] {
        assert_eq!(rust_backend::written_uri(given), written);
    }
}

#[test]
fn faker_has_its_formatters_by_name() {
    assert_eq!(
        evaluated_json("strlen(fake()->format('numerify', ['###']))").unwrap(),
        "3"
    );
}

/// The value of a case doesn't say of which enum it is: the parameter that has it does.
#[test]
fn a_parameter_says_of_which_enum_a_case_is() {
    let status =
        "(fn (\\App\\Enums\\Status $status) => $status->says())(\\App\\Enums\\Status::Open)";
    assert_eq!(evaluated_json(status).as_deref(), Ok("\"to do\""));
    let door = "(fn (?\\App\\Enums\\Door $door) => $door->says())(\\App\\Enums\\Door::Open)";
    assert_eq!(evaluated_json(door).as_deref(), Ok("\"come in\""));
    let unknown = "(fn ($status) => $status->says())(\\App\\Enums\\Status::Open)";
    assert!(evaluated_json(unknown).is_err_and(|error| error.contains("needs PHP")));
}

/// The classes of the tests call the functions of the shared files by the names that they have in PHP.
#[test]
fn a_shared_function_is_known_by_its_own_name() {
    assert_eq!(evaluated_json("room(3)").as_deref(), Ok("12"));
    assert!(evaluated_json("hall()").is_err_and(|error| error.contains("several")));
}

/// An Iterator of the application gives one item at a time, after what the body did with the one before.
#[test]
fn a_foreach_asks_an_iterator_as_it_goes() {
    let walk = "(function ($belt) { $seen = []; foreach ($belt as $at => $left) { $seen[] = [$at, $left]; \
                if ($left === 5) { $belt->left = 3; } if ($left === 1) { break; } } return [$seen, $belt->left]; })";
    let belt = rust_backend::object("App\\Services\\Belt", vec![("left".into(), Int(5))]);
    let seen = rust_backend::php(&format!("{walk}($belt)"), vec![belt]).unwrap();
    assert_eq!(seen, list![list![list![0, 5], list![1, 2], list![2, 1]], 1]);
    let other = rust_backend::object("App\\Services\\Parcel", vec![("weight".into(), Int(5))]);
    assert!(
        rust_backend::php(
            "(function ($parcel) { foreach ($parcel as $item) {} })($parcel)",
            vec![other]
        )
        .is_err()
    );
}

/// Pest names a row by its values, which is all that the case in Rust has of a row that PHP wrote.
#[test]
fn a_row_is_read_in_its_name() {
    let row = |name: &str| {
        evaluated_json(&format!(
            "\\PestRustUnit\\Suite::row('RoomTest', \"{name}\", 0)"
        ))
    };
    assert_eq!(row("('X-Key')").as_deref(), Ok("[\"X-Key\"]"));
    assert_eq!(
        row("('X-Key', 7, null)").as_deref(),
        Ok("[\"X-Key\",7,null]")
    );
    let case = "(App\\Enums\\Plan Enum (Team, 'team'), 'team', App\\Enums\\Level Enum (High, 3))";
    assert_eq!(
        evaluated_json(&format!(
            "\\PestRustUnit\\Suite::row('RoomTest', '{}', 0)",
            case.replace('\'', "\\'")
        ))
        .as_deref(),
        Ok("[\"team\",\"team\",3]")
    );
    for other in ["('It…s')", "('It's')", "dataset 'keys'", "(3.5)"] {
        assert!(row(other).is_err(), "{other}");
    }
}

/// What a case answers to something needs the code of the enum: a helper says it, and never the methods that a text has.
#[test]
fn a_method_of_an_enum_with_arguments_is_a_helper() {
    let after = "\\App\\Enums\\Status::Open->after(3)";
    assert_eq!(evaluated_json(after).as_deref(), Ok("[\"open\",3]"));
    let unknown = evaluated_json("\\App\\Enums\\Status::Open->addDays(3)").unwrap_err();
    assert!(
        unknown.contains("needs PHP (Status->addDays()"),
        "{unknown}"
    );
}

/// A cast class of the application is a helper, which reads what the row has so far and the parameters of the cast.
#[test]
fn a_cast_gets_the_row_and_its_parameters() {
    let stored = "(new \\App\\Models\\Ticket)->forceFill(['title' => 'New', 'price' => 5])->price";
    assert_eq!(
        evaluated_json(stored).as_deref(),
        Ok(r#"[5,"price",{"title":"New"},"cents","eur"]"#)
    );
}

/// `$model['column']` is the property, cast; a path may be the list of its keys.
#[test]
fn a_column_read_as_a_key_has_its_cast() {
    let read = |code: &str| {
        rust_backend::php(&format!(r"(function () {{ $post = new \App\Models\Post(['options' => ['size' => ['wide' => 3]], 'labels' => ['a', 'b']]); return json_encode({code}); }})()"), vec![])
            .unwrap()
    };
    assert_eq!(read("$post['options']['size']"), json(r#"{"wide":3}"#));
    assert_eq!(read("$post->options['size']['wide']"), json("3"));
    assert_eq!(read("$post['labels'][1]"), json(r#""b""#));
    assert_eq!(read("$post['nothing'] ?? 'none'"), json(r#""none""#));
    assert_eq!(
        read("data_get(['a.b' => ['c' => 1]], ['a.b', 'c'])"),
        json("1")
    );
    assert_eq!(
        read("data_get(['a' => []], ['a', 'c'], 'none')"),
        json(r#""none""#)
    );
}

/// What a method leaves in its parameters by reference, and a public property as its class declares it.
#[test]
fn a_method_changes_the_variables_of_its_arguments() {
    let run = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        run(
            r"(function () { $rate = 7; $kept = ['rest' => 0]; app(\App\Services\Rates::class)->split($rate, $kept['rest']); return json_encode([$rate, $kept]); })()"
        ),
        json(r#"[3,{"rest":1}]"#)
    );
    assert_eq!(
        run(r"app(\App\Services\Rates::class)->table"),
        json("rates")
    );
}

fn json(text: &str) -> Value {
    Text(text.as_bytes().to_vec())
}

/// `getTranslation()` and `$model->name = ...` of a column with a text for each language.
#[test]
fn a_text_is_the_one_of_its_language_or_of_another() {
    use rust_backend::translations::{Fallback, all, one, set};
    let stored = json(r#"{"es":"Hogar","fr":null,"it":"Casa","pt":""}"#);
    let spanish = Fallback {
        locale: Some("es".into()),
        any: false,
    };
    let any = Fallback {
        locale: Some("de".into()),
        any: true,
    };
    let read = |locale: &str, fallback| one(&stored, locale, fallback).unwrap();
    assert_eq!(read("it", None), json("Casa"));
    assert_eq!(read("fr", None), json(""));
    assert_eq!(read("fr", Some(&spanish)), json("Hogar"));
    assert_eq!(read("en", Some(&any)), json("Hogar"));
    assert_eq!(one(&Null, "es", Some(&any)).unwrap(), Null);
    assert_eq!(all(&stored).unwrap().len(), 2);

    assert_eq!(
        set(&stored, "en", &json("Home")).unwrap(),
        json(r#"{"es":"Hogar","it":"Casa","en":"Home"}"#)
    );
    assert_eq!(
        set(&Null, "en", &json("Home")).unwrap(),
        json(r#"{"en":"Home"}"#)
    );
    let texts = Value::Array(vec![
        (json("it"), json("Dimora")),
        (json("en"), json("Home")),
    ]);
    assert_eq!(
        set(&stored, "es", &texts).unwrap(),
        json(r#"{"es":"Hogar","it":"Dimora","en":"Home"}"#)
    );
    assert_eq!(
        set(&stored, "es", &Value::Array(vec![])).unwrap(),
        json("[]")
    );
}

/// A helper finds the name that the test gave to Laravel hashed, and none of another case.
#[test]
fn the_ids_of_a_test_grow_within_a_millisecond() {
    let ids: Vec<String> = (0..5_000).map(|_| rust_backend::uuid7()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        ids.iter()
            .all(|id| id.as_bytes()[14] == b'7' && b"89ab".contains(&id.as_bytes()[19]))
    );
}

#[test]
fn an_ordered_uuid_begins_with_its_time() {
    let ticks = |uuid: &str| u128::from_str_radix(&uuid.replace('-', "")[..12], 16).unwrap();
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
            / 10
    };
    let before = now();
    let uuid = rust_backend::ordered_uuid();
    // The tests beside this one make others, each with a later tick than the last, so the clock can be behind.
    assert!((before..=now() + 10_000).contains(&ticks(&uuid)));
    assert_eq!((uuid.len(), uuid.as_bytes()[14]), (36, b'4'));
}

#[test]
fn a_hash_leads_to_the_text_that_the_case_hashed() {
    use rust_backend::language::{forget_hashes, text_of_md5};
    let hash = rust_backend::php("md5('uploads'.7)", vec![]).unwrap();
    let hash = rust_backend::string(&hash).unwrap();
    assert_eq!(text_of_md5(&hash).as_deref(), Some("uploads7"));
    assert_eq!(text_of_md5("d41d8cd98f00b204e9800998ecf8427e"), None);
    forget_hashes();
    assert_eq!(text_of_md5(&hash), None);
}

/// The value of an element may be an assignment, which the elements after it read.
#[test]
fn an_element_of_an_array_may_name_its_value() {
    let sums = "(function () { return ['net' => $net = 5, $tax = 2, 'total' => $net + $tax]; })()";
    assert_eq!(
        evaluated_json(sums).as_deref(),
        Ok(r#"{"net":5,"0":2,"total":7}"#)
    );
}

/// Eloquent has no `= ANY(...)`: it gives each value of the list a mark and a binding.
#[test]
fn a_query_with_a_list_is_the_one_of_eloquent() {
    use rust_backend::answers::spread_marks;
    assert_eq!(
        spread_marks(
            r#"select * from "tasks" where "kind" = ? and "id" = ANY (?) order by "id" for update"#,
            &[None, Some(2)]
        ),
        r#"select * from "tasks" where "kind" = ? and "id" in (?, ?) order by "id" for update"#
    );
    // A list that goes elsewhere stays one value, as does one of a query with more marks than values.
    let unnested = "select * from unnest(?)";
    assert_eq!(spread_marks(unnested, &[Some(2)]), unnested);
    let twice = r#""id" = any (?) or "root_id" = any (?)"#;
    assert_eq!(spread_marks(twice, &[Some(2)]), twice);
}

/// The name that Pest gives a row, only when it says the values whole.
#[test]
fn the_name_of_a_row_has_its_values() {
    let row = rust_backend::language::row;
    let text = |value: &str| Text(value.as_bytes().to_vec());
    assert_eq!(
        row("('X-Key', 7, -1, true, null)"),
        Some(list![text("X-Key"), 7, -1, true, Null])
    );
    assert_eq!(row("('')"), Some(list![text("")]));
    for other in [
        "X-Key",
        "('a long text…')",
        "('a long text...')",
        r"('two\nlines')",
        "('it's')",
        "(1.5)",
        "([…])",
        "(App\\Models\\User Object (...))",
        "()",
    ] {
        assert_eq!(row(other), None, "{other}");
    }
}

#[test]
fn the_name_of_a_where_has_its_columns() {
    let columns = |name| rust_backend::language::columns_in_name(name);
    assert_eq!(columns("whereCode"), Some(vec!["code".to_owned()]));
    assert_eq!(
        columns("whereOwnerIdAndKind"),
        Some(vec!["owner_id".to_owned(), "kind".to_owned()])
    );
    assert_eq!(columns("whereAndroid"), Some(vec!["android".to_owned()]));
    assert_eq!(columns("where"), None);
    assert_eq!(columns("wherever"), None);
}

/// What afterEach() sets back is for the next case: only something that asks the application again needs it.
#[test]
fn a_value_that_after_each_sets_back_is_for_the_next_case() {
    within_an_application("a value set back", || {
        let step = |code: &str| rust_backend::php(code, vec![]);
        step("config(['app.name' => 'One'])")?;
        // The application has its configuration from the first thing that asks it.
        step("$this->get('/')")?;
        let during = step("config(['app.name' => 'Two'])").unwrap_err();
        assert!(during.to_string().contains("changes after a request"));
        rust_backend::body_ended();
        step("config(['app.name' => 'Two'])")?;
        assert!(rust_backend::reconfigured().is_err());
        Ok(())
    });
}

/// The translator gives a method named as a check this way: the function throws what the method does.
#[test]
fn a_guard_of_a_service_is_its_method() {
    let guard = |collection: &str, method: &str, arguments: &str| {
        rust_backend::php(
            &format!("applicationGuard(collect({collection}), '{method}')({arguments})"),
            vec![],
        )
    };
    assert_eq!(guard("[3, 4]", "get", "1").unwrap(), Value::Int(4));
    assert_eq!(
        guard("[3, 4]", "implode", "'-'").unwrap(),
        Value::from("3-4")
    );
    assert!(guard("[3, 4]", "sole", "").is_err());
}

/// `throw (new ModelNotFoundException)->setModel(...)`, with the messages of Laravel.
#[test]
fn a_missing_model_has_the_message_of_laravel() {
    let of = |code: &str| rust_backend::php(code, vec![]).unwrap();
    let new = "(new Illuminate\\Database\\Eloquent\\ModelNotFoundException)";
    assert_eq!(
        of(&format!("{new}->setModel('App\\Desk')->getMessage()")),
        Value::from("No query results for model [App\\Desk].")
    );
    assert_eq!(
        of(&format!(
            "{new}->setModel('App\\Desk', [3, 4])->getMessage()"
        )),
        Value::from("No query results for model [App\\Desk] 3, 4")
    );
    assert_eq!(
        of(&format!("{new}->setModel('App\\Desk', 3)->getIds()[0]")),
        Value::Int(3)
    );
    assert_eq!(
        of(&format!("{new}->setModel('App\\Desk')->getModel()")),
        Value::from("App\\Desk")
    );
    assert_eq!(
        of(&format!(
            "{new} instanceof \\Illuminate\\Database\\RecordsNotFoundException"
        )),
        Value::Bool(true)
    );
}

#[test]
fn a_password_has_one_of_each_kind() {
    let of = |code: &str| rust_backend::php(code, vec![]).unwrap();
    for _ in 0..20 {
        assert_eq!(
            of(
                r"(function () { $made = Str::password(); return [strlen($made), preg_match('/[a-zA-Z]/', $made), preg_match('/[0-9]/', $made), preg_match('/[^a-zA-Z0-9]/', $made), preg_match('/\\s/', $made)]; })()"
            ),
            of("[32, 1, 1, 1, 0]")
        );
        assert_eq!(
            of(r"preg_match('/^[0-9]{6}$/', Str::password(6, letters: false, symbols: false))"),
            Value::Int(1)
        );
        assert_eq!(
            of("collect(['a' => 3, 'b' => 1, 'c' => 2])->shuffle()->sort()->values()->all()"),
            of("[1, 2, 3]")
        );
        assert_eq!(of("strlen(Str::password(1))"), Value::Int(1));
        assert_eq!(of("Str::password(0)"), Value::Text("".into()));
    }
}

#[test]
fn a_password_needs_a_kind_of_letters() {
    let made = rust_backend::php("Str::password(8, false, false, false)", vec![]).unwrap_err();
    let thrown = made.downcast_ref::<ServiceException>().unwrap();
    assert!(
        rust_backend::string(&thrown.message)
            .unwrap()
            .contains("At least one character pool")
    );
}

/// serde refuses some of what PHP reads, which is no null.
#[test]
fn json_that_only_php_reads_needs_php() {
    let deep = format!("json_decode('{}{{}}{}')", "[".repeat(200), "]".repeat(200));
    for code in ["json_decode('{\"a\":1e999}')", deep.as_str()] {
        let why = rust_backend::php(code, vec![]).unwrap_err().to_string();
        assert!(why.contains("needs PHP"), "{why}");
    }
}

/// Carbon counts its week() from the one of January 1, as the language of the application says.
#[test]
fn the_week_of_a_date_is_the_iso_one_only_by_its_name() {
    let of = |name: &str| {
        rust_backend::php(
            &format!("\\Carbon\\Carbon::parse('2027-01-01')->{name}()"),
            vec![],
        )
    };
    assert_eq!(of("isoWeek").unwrap(), Value::Int(53));
    assert!(of("week").unwrap_err().to_string().contains("needs PHP"));
}

#[test]
fn the_exception_of_validation_says_the_first_message_and_how_many_more() {
    let of = |code: &str| {
        let code = format!("\\Illuminate\\Validation\\ValidationException::withMessages({code}");
        rust_backend::php(&code, vec![]).unwrap()
    };
    assert_eq!(of("['a' => 'No.'])->getMessage()"), Value::from("No."));
    assert_eq!(
        of("['a' => ['No.', 'No.'], 'b' => ['Neither.', 'Nor.'], 'c' => []])->getMessage()"),
        Value::from("No. (and 2 more errors)")
    );
    assert_eq!(
        of("['a' => ['No.', 'No.'], 'b' => 'Neither.', 'c' => []])->errors()"),
        rust_backend::php("['a' => ['No.'], 'b' => ['Neither.']]", vec![]).unwrap()
    );
    assert_eq!(
        of("['a' => ['No.', 'Never.']])->getMessage()"),
        Value::from("No. (and 1 more error)")
    );
    assert_eq!(
        of("[])->getMessage()"),
        Value::from("The given data was invalid.")
    );
    assert_eq!(of("['a' => 'No.'])->status"), Value::Int(422));
}

#[test]
fn a_query_ends_at_a_zero_byte_as_in_php() {
    let code = r#"(function () { parse_str("a=1\0x&b=2", $r); parse_str('a=1%00x&b=2', $s); return json_encode([$r, $s]); })()"#;
    let gives = rust_backend::php(code, vec![]).unwrap();
    let gives = String::from_utf8(gives.concat_bytes().unwrap()).unwrap();
    assert_eq!(vec![gives], php_lines(&format!("echo {code};"), &[]));
}

#[test]
fn a_file_that_a_test_opens_reads_and_writes_as_in_php() {
    let folder = std::env::temp_dir().join(format!("php-functions-files-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("rows.csv");
    let rows = "function ($h) { foreach ([['a', 'b c'], ['x\"y', null], [1.5, true]] as $row) { fputcsv($h, $row, ',', '\"', '\\\\'); } return [ftell($h), fclose($h), is_resource($h)]; }";
    let lines = "function ($h) { $r = []; while (($l = fgets($h)) !== false) { $r[] = [$l, feof($h), ftell($h)]; } return [$r, feof($h), rewind($h), feof($h), stream_get_contents($h), fread($h, 1)]; }";
    let cells = "function ($h) { $r = []; while (($l = fgetcsv($h, 0, ',', '\"', '\\\\')) !== false) { $r[] = $l; } fclose($h); return $r; }";
    let sparse =
        "function ($h) { return [fwrite($h, '%PDF'), fseek($h, 9), fwrite($h, 'Z'), ftell($h)]; }";
    let both = "function ($h) { $r = [fgets($h), fwrite($h, 'XY'), ftell($h), ftruncate($h, 5), ftell($h), rewind($h)]; $r[] = stream_get_contents($h); return $r; }";
    let more = "function ($h) { return [ftell($h), fwrite($h, 'more'), ftell($h), fclose($h)]; }";
    let cases = [
        ("w", "old", rows),
        ("wb+", "old", both),
        ("r", "one\ntwo", lines),
        ("rb", "one\ntwo\n", lines),
        ("r", "", lines),
        ("r", "a,\"b\nc\"\r\n\n1,2", cells),
        ("w", "", sparse),
        ("r+", "one\ntwo\nthree", both),
        ("c+", "one\ntwo\nthree", both),
        ("a", "old ", more),
        ("a", "", rows),
    ];
    let (mut rust, mut asked) = (Vec::new(), Vec::new());
    for (mode, before, body) in cases {
        std::fs::write(&path, before).unwrap();
        let stream = rust_backend::language::open_file(&path, mode).unwrap();
        let gives = rust_backend::php(&format!("json_encode(({body})($a))\0a"), vec![stream]);
        let gives = String::from_utf8(gives.unwrap().concat_bytes().unwrap()).unwrap();
        rust.push(format!("{gives} {}", hex(&std::fs::read(&path).unwrap())));
        asked.push(format!(
            "file_put_contents($p, hex2bin('{}')); $h = fopen($p, '{mode}'); echo json_encode(({body})($h)), ' ', bin2hex(file_get_contents($p)), \"\\n\"; is_resource($h) && fclose($h);",
            hex(before.as_bytes())
        ));
    }
    let code = format!("$p = '{}'; {}", path.display(), asked.join(" "));
    assert_eq!(rust, php_lines(&code, &[]));

    // PHP warns of these, or what it gives depends on what it had read before.
    let refused = |mode: &str, body: &str| {
        let stream = rust_backend::language::open_file(&path, mode).unwrap();
        rust_backend::php(&format!("({body})($a)\0a"), vec![stream]).is_err()
    };
    assert!(refused("r", "function ($h) { return fwrite($h, 'x'); }"));
    assert!(refused("w", "function ($h) { return fgets($h); }"));
    assert!(refused("a+", "function ($h) { return fgets($h); }"));
    let stream = rust_backend::language::open_file(&path, "r").unwrap();
    std::fs::write(&path, "written by another").unwrap();
    assert!(rust_backend::php("fgets($a)\0a", vec![stream]).is_err());
    assert!(rust_backend::language::open_file(&path, "x").is_err());
    assert!(rust_backend::language::open_file(&folder.join("none"), "r").is_err());

    // Two streams of one file: after one writes, what the other had read is old, whatever the time of the file says.
    let two = |modes: [&str; 2], body: &str| {
        std::fs::write(&path, "one\ntwo").unwrap();
        let streams = modes.map(|mode| rust_backend::language::open_file(&path, mode).unwrap());
        rust_backend::php(&format!("({body})($a, $b)\0a\0b"), streams.to_vec())
    };
    let read = "function ($a, $b) { fwrite($a, 'ONE'); return fgets($b); }";
    assert!(two(["r+", "r"], read).is_err());
    let written = "function ($a, $b) { fwrite($a, 'ONE'); fwrite($b, 'x'); return fgets($b); }";
    assert!(two(["r+", "r+"], written).is_err());
    let apart = "function ($a, $b) { return [fwrite($a, 'ONE'), fwrite($b, 'two')]; }";
    assert_eq!(two(["w", "w"], apart).unwrap(), list![3, 3]);
    let own = "function ($a, $b) { fgets($b); fwrite($a, 'ONE'); rewind($a); return fgets($a); }";
    assert_eq!(two(["r+", "r"], own).unwrap(), text("ONE\n"));

    // A case leaves none to the next one.
    rust_backend::language::forget_streams();
    let first = rust_backend::language::open_file(&path, "r").unwrap();
    assert_eq!(rust_backend::plain_object(&first).unwrap().1[0].1, Int(0));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_marks_of_a_statement_take_its_values_as_pdo_gives_them() {
    let of = |sql: &str, values: &str| {
        let values = rust_backend::php(values, vec![]).unwrap();
        rust_backend::language::with_marks(sql, &values).unwrap()
    };
    let is = |sql: &str, values: &[Value]| Some((sql.to_owned(), values.to_vec()));
    let (one, five) = (Value::from("1"), Value::from("5"));
    assert_eq!(
        of(
            "update t set a = ?, b = ?, c = ? where id = ?",
            "[true, null, 'x', 5]"
        ),
        is(
            "update t set a = $1, b = $2, c = $3 where id = $4",
            &[one.clone(), Value::Null, Value::from("x"), five.clone()]
        )
    );
    assert_eq!(
        of("select 'a?:b', \"c?\", ?::int -- why?\n, /* ? */ 1", "[5]"),
        is(
            "select 'a?:b', \"c?\", $1::int -- why?\n, /* ? */ 1",
            std::slice::from_ref(&five)
        )
    );
    assert_eq!(
        of("select :b, :a, :b", "['a' => 1, ':b' => 5]"),
        is("select $2, $1, $2", &[one, five])
    );
    assert_eq!(
        of("select data ?? 'key'", "[]"),
        is("select data ? 'key'", &[])
    );
    // PHP refuses these, or each version of it reads them in its own way.
    assert_eq!(of("select ?", "[]"), None);
    assert_eq!(of("select ?", "[1, 2]"), None);
    assert_eq!(of("select ?", "[1 => 1]"), None);
    assert_eq!(of("select :a", "['b' => 1]"), None);
    assert_eq!(of("select $x$ ? $x$, ?", "[1]"), None);
}

#[test]
fn sql_in_the_place_of_a_column_is_a_condition_of_sql() {
    let raw = |code: &str| rust_backend::php(code, vec![]).unwrap();
    let list = |values: &[Value]| {
        Value::Array(
            values
                .iter()
                .enumerate()
                .map(|(at, value)| (Value::Int(at as i64), value.clone()))
                .collect(),
        )
    };
    let made = |name: &str, args: &[Value]| rust_backend::language::raw_method(name, args).unwrap();
    let lower = raw("DB::raw('lower(name)')");
    let (a, b) = (Value::from("a"), Value::from("b"));
    let is = |sql: &str, values: &[Value]| Some(("whereRaw", vec![Value::from(sql), list(values)]));
    assert_eq!(
        made("whereIn", &[lower.clone(), list(&[a.clone(), b.clone()])]),
        is("lower(name) in (?, ?)", &[a.clone(), b.clone()])
    );
    assert_eq!(
        made("whereIn", &[lower.clone(), list(&[])]),
        is("0 = 1", &[])
    );
    assert_eq!(
        made("whereNotIn", &[lower.clone(), list(&[])]),
        is("1 = 1", &[])
    );
    assert_eq!(
        made("where", &[lower.clone(), a.clone()]),
        is("lower(name) = ?", &[a.clone()])
    );
    assert_eq!(
        made("where", &[lower.clone(), Value::from("LIKE"), a.clone()]),
        is("lower(name)::text like ?", &[a.clone()])
    );
    assert_eq!(
        made("where", &[lower.clone(), Value::Null]),
        is("lower(name) is null", &[])
    );
    assert_eq!(
        made("orderByDesc", &[lower.clone()]),
        Some(("orderByRaw", vec![Value::from("lower(name) desc")]))
    );
    assert_eq!(made("where", &[a, b]), None);
    assert!(rust_backend::language::raw_method("groupBy", &[lower]).is_err());
}

/// The Str of laravel-json-api/core has a method that Laravel's has not.
#[test]
fn the_str_of_json_api_has_underscore() {
    let of = |code: &str| rust_backend::php(code, vec![]);
    assert_eq!(
        of("\\LaravelJsonApi\\Core\\Support\\Str::underscore('sumMax-at')").unwrap(),
        Value::from("sum_max_at")
    );
    assert!(of("\\Illuminate\\Support\\Str::underscore('sumMax')").is_err());
}

/// What Date::dateTimeToExcel() of PhpSpreadsheet gives, by the clocks of the date.
#[test]
fn a_date_is_the_serial_number_of_a_sheet() {
    let of = |date: &str| {
        let code = format!(
            "\\PhpOffice\\PhpSpreadsheet\\Shared\\Date::dateTimeToExcel(new \\DateTime('{date}', new \\DateTimeZone('Asia/Tokyo')))"
        );
        rust_backend::php(&code, vec![])
    };
    for (date, serial) in [
        ("2026-03-31 00:00:00", 46112.0),
        ("2026-01-15 13:45:30", 46037.57326388889),
        ("1900-02-28 00:00:00", 59.0),
        ("1900-03-01 06:00:00", 61.25),
        ("2024-12-31 23:59:59", 45657.99998842592),
    ] {
        assert_eq!(of(date).unwrap(), Value::Float(serial), "{date}");
    }
    assert!(of("1899-12-30 00:00:00").is_err());
}

/// Unlike assertIncluded(), it lets the document have others, and the type is the one that the check says.
#[test]
fn a_document_is_told_to_have_one_included_resource() {
    let application = |_: &[(String, Value)]| {
        laravel::Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_routing(|routing, _| {
                routing.routes(|route| {
                    route.get("/posts/1", async || {
                        laravel::http::Json(serde_json::json!({
                            "data": {"type": "posts", "id": "1"},
                            "included": [
                                {"type": "people", "id": "7", "attributes": {"name": "Ana"}},
                                {"type": "tags", "id": "9"},
                            ],
                        }))
                    });
                });
            })
            .create()
    };
    rust_backend::run("one included resource", application, &[], || {
        let php = |check: &str| {
            let request = "$this->jsonApi()->expects('posts')->get('/posts/1')";
            rust_backend::php(&format!("{request}->{check}"), vec![])
        };
        php("assertIsIncluded('people', '7')")?;
        php("assertIsIncluded('tags', 9)")?;
        for absent in ["'people', '9'", "'people', '8'", "'posts', '1'"] {
            let error = php(&format!("assertIsIncluded({absent})")).unwrap_err();
            assert!(error.to_string().contains("/included has no"), "{error}");
        }
        Ok(())
    });
}

#[test]
fn a_query_string_is_read_as_parse_str_does() {
    let php = |code: &str| rust_backend::php(code, vec![]).unwrap();
    assert_eq!(
        php("queryParams('a=1&b[]=x&b[]=y&c[d]=z+1&e')"),
        array!["a" => "1", "b" => list!["x", "y"], "c" => array!["d" => "z 1"], "e" => ""]
    );
}

#[test]
fn a_function_of_the_tests_expects_as_a_test_does() {
    let run = |code: &str| rust_backend::php(&format!("(function () {{ {code} }})()"), Vec::new());
    for holds in [
        "expect([1, 2])->toHaveCount(2, 'a message')->toContain(1, 2)->not->toContain(3)->toBeArray();",
        "expect(null)->toBeNull()->and('Ada')->not->toBe('Bob')->toStartWith('A');",
        "expect(['a' => 1])->toHaveKey('a')->toHaveKey('a', 1);",
        "expect(200)->toBeGreaterThanOrEqual(200)->toBeLessThan(300)->toBeIn([200, 201]);",
    ] {
        run(holds).unwrap_or_else(|error| panic!("{holds}: {error}"));
    }
    // A failure says no need of PHP; what isn't known does.
    for fails in [
        "expect([1])->toHaveCount(2);",
        "expect([1])->toContain(1, 2);",
        "expect('Ada')->not->toBe('Ada');",
        "expect(1)->not->toBeNull()->toBeNull();",
        "expect(['a' => 1])->toHaveKey('a', 2);",
    ] {
        let error = run(fails).unwrap_err();
        assert!(
            error.downcast_ref::<rust_backend::Failed>().is_some(),
            "{fails}: {error}"
        );
    }
    let error = run("expect([1])->toBeSomethingOfTheProject();").unwrap_err();
    assert!(error.to_string().contains("needs PHP"), "{error}");
}

/// The answers are those of PHP 8.4 for the same document.
#[test]
fn a_document_of_xml_is_read_as_php_reads_it() {
    let source = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- one -->
<a:list xmlns:a="urn:one" xmlns="urn:two" xmlns:s="urn:s">
  <row s:name="Año &amp; &#x25;" name="c1"/>
  <row name="c2">text <b>bold</b> tail</row>
  <a:part><id>7</id><sum cur="EUR">12.50</sum></a:part>
  <a:part><id>8</id><sum cur="USD">3</sum><![CDATA[<raw>]]></a:part>
</a:list>
"#;
    let read = |keeps_blanks: bool, code: &str| {
        let code = format!(
            "(function (string $xml, bool $keeps) {{ $d = new \\DOMDocument; $d->preserveWhiteSpace = $keeps; $d->loadXML($xml); \
             $x = new \\DOMXPath($d); $x->registerNamespace('t', 'urn:two'); {code} }})($xml, $keeps)"
        );
        match rust_backend::php(&code, vec![Value::from(source), Value::from(keeps_blanks)]) {
            Ok(Value::Text(text)) => String::from_utf8(text).unwrap(),
            other => panic!("{code}: {other:?}"),
        }
    };
    for (code, expected) in [
        (
            r#"$out = []; foreach ($x->query('//t:row') as $row) { $line = []; foreach ($row->attributes as $attribute) { $line[] = [$attribute->name, $attribute->nodeName, $attribute->value]; } $out[] = $line; } return json_encode($out, JSON_UNESCAPED_UNICODE);"#,
            r#"[[["name","s:name","Año & %"],["name","name","c1"]],[["name","name","c2"]]]"#,
        ),
        (
            r#"return json_encode([$x->query('//t:row')->length, $x->query('//row')->length, $x->query('/a:list/a:part')->count(), $x->query('//t:id')->item(1)->textContent, $x->query('//t:id')->item(9)]);"#,
            r#"[2,0,2,"8",null]"#,
        ),
        (
            r#"return json_encode([$x->evaluate("string(//a:part[t:id='8']/t:sum)"), $x->evaluate('string((//a:part)[1]/t:sum/@cur)'), $x->evaluate('count(//a:part/*)'), $x->evaluate('string(//a:part[2]/t:sum/@cur)'), $x->evaluate('count(//t:*)')]);"#,
            r#"["3","EUR",4,"USD",7]"#,
        ),
        (
            r#"return json_encode([$x->query('/a:list/*[local-name()="row"]')->length, $x->evaluate('//t:id = 8'), $x->evaluate('//t:id != 8'), $x->evaluate("count(//*[contains(@name, 'c')])"), $x->evaluate('string(//t:row[last()]/@name)')]);"#,
            r#"[2,true,true,2,"c2"]"#,
        ),
        (
            r#"$row = $x->query('//t:row')->item(0); return json_encode([$row->getAttribute('name'), $row->getAttributeNS('urn:s', 'name'), $row->getAttribute('s:name'), $row->getAttribute('none'), $row->getAttributeNS('urn:s', 'none'), $row->hasAttribute('name'), $row->localName, $row->nodeName, $row->namespaceURI, $row->prefix], JSON_UNESCAPED_UNICODE);"#,
            r#"["c1","Año & %","Año & %","","",true,"row","row","urn:two",""]"#,
        ),
        (
            r#"return json_encode([$d->getElementsByTagName('row')->length, $d->getElementsByTagName('part')->length, $d->getElementsByTagName('a:part')->length, $d->getElementsByTagNameNS('*', 'part')->length, $d->documentElement->nodeName, $d->documentElement->getElementsByTagNameNS('urn:two', '*')->length]);"#,
            r#"[2,2,0,2,"a:list",7]"#,
        ),
        (
            r#"$part = $x->query('//a:part')->item(1); return json_encode([$x->query('t:id', $part)->item(0)->textContent, $x->query('.//t:sum', $part)->length, $x->evaluate('string(@none)', $part)]);"#,
            r#"["8",1,""]"#,
        ),
        // Without a node, a path begins at the root element.
        (
            r#"return json_encode([$x->query('t:row')->length, $x->query('a:list')->length, $x->query('.')->item(0)->nodeName, $x->evaluate('string(t:row/@name)')]);"#,
            r#"[2,0,"a:list","c1"]"#,
        ),
    ] {
        assert_eq!(read(true, code), expected, "{code}");
        assert_eq!(read(false, code), expected, "{code}");
    }
    let content = "return json_encode([$d->documentElement->textContent, $x->query('//t:row')->item(1)->nodeValue]);";
    assert_eq!(
        read(true, content),
        r#"["\n  \n  text bold tail\n  712.50\n  83<raw>\n","text bold tail"]"#
    );
    assert_eq!(
        read(false, content),
        r#"["text bold tail712.5083<raw>","text bold tail"]"#
    );
    // The blanks that libxml leaves out.
    let without_blanks = |source: &str| {
        let code = "(function (string $xml) { $d = new \\DOMDocument; $d->preserveWhiteSpace = false; $d->loadXML($xml); return $d->documentElement->textContent; })($xml)";
        rust_backend::php(code, vec![Value::from(source)]).map_err(|error| error.to_string())
    };
    for (source, expected) in [
        ("<a> <b/> </a>", ""),
        ("<a> </a>", " "),
        ("<a>&#32;<b/></a>", " "),
        ("<a> &#32; <b/></a>", "   "),
        ("<a>x<b/></a>", "x"),
    ] {
        assert_eq!(
            without_blanks(source),
            Ok(Value::from(expected)),
            "{source}"
        );
    }
    for source in [
        "<a> <b/>text</a>",
        "<a>\n <!--c-->\n</a>",
        "<a xml:space=\"preserve\"> <b/> </a>",
        "<a><b/> <![CDATA[ ]]></a>",
    ] {
        let error = without_blanks(source).unwrap_err();
        assert!(error.contains("needs PHP"), "{source}: {error}");
    }
    // What isn't read, or isn't XML, is left to PHP.
    let code =
        "(function (string $xml) { $d = new \\DOMDocument; return $d->loadXML($xml); })($xml)";
    for source in [
        "<?xml version = \"1.0\" encoding = 'utf-8' ?><a/>",
        "<?xml version='1.1' standalone='yes'?>\n<a/>",
        "<?xml version=\"1.\"?><a/>",
        "<!----><a><!-- a - b --></a>",
        "<?xml-s x?><a><?foo\tbar?><?foo?></a>",
    ] {
        let read = rust_backend::php(code, vec![Value::from(source)]).unwrap();
        assert_eq!(read, Value::from(true), "{source}");
    }
    for source in [
        "<a><b></a>",
        "<!DOCTYPE a><a/>",
        "<a b=1/>",
        "<x:a/>",
        "<?xml foo?><a/>",
        "<?xml?><a/>",
        "<?xml encoding=\"utf-8\" version=\"1.0\"?><a/>",
        "<?xml version=\"2.0\"?><a/>",
        "<?xml version=\"1.0\" standalone=\"yes\" encoding=\"utf-8\"?><a/>",
        "<?xml version=\"1.0\"encoding=\"utf-8\"?><a/>",
        "<?xml version=\"1.0\" encoding=\"\"?><a/>",
        " <?xml version=\"1.0\"?><a/>",
        "<a><?xml version=\"1.0\"?></a>",
        "<?XML x?><a/>",
        "<? foo?><a/>",
        "<?foo=bar?><a/>",
        "<a><!-- x ---></a>",
        "<!-- a -- b --><a/>",
        "<a>\u{fffe}</a>",
        "<a>&#xFFFE;</a>",
    ] {
        let error = rust_backend::php(code, vec![Value::from(source)]).unwrap_err();
        assert!(error.to_string().contains("needs PHP"), "{source}: {error}");
    }
}

/// The answers are those of OpenSpout 5 for the same file, which has texts in both ways, formats of dates and of numbers,
/// rows without cells and a sheet of 400 rows.
#[test]
fn a_spreadsheet_has_the_rows_that_openspout_reads() {
    let read = |code: &str| {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/spreadsheets/book.xlsx");
        let code = format!(
            "(function (string $file) {{ $reader = new \\OpenSpout\\Reader\\XLSX\\Reader; $reader->open($file); {code} }})($file)"
        );
        match rust_backend::php(&code, vec![Value::from(file)]).unwrap() {
            Value::Text(text) => String::from_utf8(text).unwrap(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        read(
            "$all = []; foreach ($reader->getSheetIterator() as $at => $sheet) { $all[] = [$at, $sheet->getName(), $sheet->isVisible()]; } return json_encode($all);"
        ),
        r#"[[1,"Sales & more",true],[2,"Hidden",false]]"#
    );
    assert_eq!(
        read(
            "$all = []; foreach ($reader->getSheetIterator() as $sheet) { foreach ($sheet->getRowIterator() as $row) { $all[] = $row->toArray(); } break; } return json_encode($all, JSON_UNESCAPED_UNICODE);"
        ),
        concat!(
            r#"[["trimmed"," kept ","twoparts","Ñandú <3 € \u0007 _x0007_"],[12,12.5,1000,-0.1],"#,
            r#"["2026-01-01 00:00:00","2026-01-01 18:00:00",46023.5,46023],["",true,false,"in line"],"#,
            r#"{"0":"=A1&\"x\"","1":"","3":"text"},[1,"=no formula",7.25]]"#
        )
    );
    assert_eq!(
        read(
            "$sum = ''; foreach ($reader->getSheetIterator() as $sheet) { $sum = ''; foreach ($sheet->getRowIterator() as $row) { $sum = md5($sum.json_encode($row->toArray())); } } return $sum;"
        ),
        "4a5f5a69dfbcc16f76d5b4615a78cf2e"
    );
}

/// The answers beside each step are those of the packages, which `steps/run.sh` writes again.
#[test]
fn spreadsheets_are_written_and_read_as_their_packages_do() {
    let steps = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/spreadsheets/steps");
    let book = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/spreadsheets/book.xlsx");
    let dir = std::env::temp_dir().join(format!("steps_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The last ones read what the first ones wrote.
    for step in ["cells", "saved", "fast", "csv", "formulas", "spout", "more"] {
        let code = std::fs::read_to_string(format!("{steps}/{step}.php")).unwrap();
        let code = format!(
            "(function (string $dir, string $book) {{ {} }})($dir, $book)\0dir\0book",
            code.trim_start_matches("<?php")
        );
        let made = rust_backend::php(
            &code,
            vec![Value::from(dir.to_str().unwrap()), Value::from(book)],
        );
        let answer = std::fs::read_to_string(format!("{steps}/{step}.json")).unwrap();
        assert_eq!(
            made.unwrap_or_else(|error| panic!("{step}: {error}")),
            Value::from(answer.trim_end()),
            "{step}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The answer beside the steps is that of the package, which `tests/packages.sh` writes again.
fn answers_as_its_package(of: &str) {
    let steps = format!("{}/tests/{of}/steps", env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(format!("{steps}.php")).unwrap();
    let code = format!("(function () {{ {} }})()", code.trim_start_matches("<?php"));
    let made = rust_backend::php(&code, vec![]).unwrap();
    let answer = std::fs::read_to_string(format!("{steps}.json")).unwrap();
    assert_eq!(made, Value::from(answer.trim_end()));
}

#[test]
fn a_pdf_is_the_one_that_fpdf_writes() {
    answers_as_its_package("pdfs");
}

#[test]
fn a_json_schema_takes_what_opis_takes() {
    answers_as_its_package("schemas");
}

/// What the packages refuse, and what depends on which version of them is installed.
#[test]
fn what_a_package_refuses_needs_php() {
    let book = "$b = new \\PhpOffice\\PhpSpreadsheet\\Spreadsheet; $s = $b->getActiveSheet();";
    let spout = "$w = new \\OpenSpout\\Writer\\XLSX\\Writer; $file = $dir.'/refused.xlsx';";
    let fast = "$fast = new \\Rap2hpoutre\\FastExcel\\FastExcel([['a' => 1], ['a' => 2]]);";
    let image = "$i = new \\Imagick; $i->newImage(90, 70, 'white');";
    let schema = "$t = new \\Illuminate\\JsonSchema\\JsonSchemaTypeFactory;";
    let xml = "$x = simplexml_load_string('<a><b>1</b><b>2</b></a>');";
    let opis = |schema: &str, value: &str| {
        format!(
            "(new \\Opis\\JsonSchema\\Validator)->validate({value}, json_decode('{schema}'))->isValid();"
        )
    };
    let dir = std::env::temp_dir().join(format!("refused_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut taken = Vec::new();
    for (made, step, why) in [
        (
            book,
            "$s->setCellValue('A1', 1234.56)->toArray();",
            "its version",
        ),
        (
            book,
            "$s->setCellValue('A1', -1000.1)->getCell('A1')->getFormattedValue();",
            "its version",
        ),
        (
            book,
            "$s->setCellValue('A1', 1234567.89)->getCell('A1')->getValueString();",
            "its version",
        ),
        (book, "$s->setCellValue('ZZZ1', 1);", "the cell"),
        (book, "$s->setCellValue('XFE1', 1);", "the cell"),
        (book, "$s->setCellValue('A1048577', 1);", "the cell"),
        (book, "$s->setCellValue([16385, 1], 1);", "the cell"),
        (book, "$s->setCellValue('A01', 1);", "the cell"),
        (book, "clone $b;", "a clone of"),
        (book, "clone $s;", "a clone of"),
        (
            book,
            "(new \\PhpOffice\\PhpSpreadsheet\\Writer\\Xlsx($b))->save('/usr/local/refused.xlsx');",
            "not a file of the test",
        ),
        (
            book,
            "(new \\PhpOffice\\PhpSpreadsheet\\Writer\\Xlsx($b))->save($dir.'/../refused.xlsx');",
            "not a file of the test",
        ),
        (
            spout,
            "$w->openToFile($dir.'/no such folder/a.xlsx');",
            "isn't there",
        ),
        (
            spout,
            "$w->openToFile('/usr/local/refused.xlsx');",
            "not a file of the test",
        ),
        (
            spout,
            "$w->openToFile($file); $w->getCurrentSheet()->setName('One'); $w->addNewSheetAndMakeItCurrent()->setName('One');",
            "two sheets",
        ),
        (
            spout,
            "$w->openToFile($file); $w->getCurrentSheet()->setName('Sheet2'); $w->addNewSheetAndMakeItCurrent();",
            "two sheets",
        ),
        (
            fast,
            "$fast->export($dir.'/refused.xlsx', fn ($row, $key = 'none') => ['k' => $key]);",
            "version of FastExcel",
        ),
        (
            fast,
            "$fast->export($dir.'/refused.xlsx', fn ($row) => $row['a'] > 1 ? $row : null);",
            "version of FastExcel",
        ),
        ("$p = new \\FPDF;", "clone $p;", "a clone of"),
        (
            "$p = new \\FPDF;",
            "$p->Output('F', '/usr/local/refused.pdf');",
            "not a file of the test",
        ),
        (image, "$i->setImageFormat('nope');", "setImageFormat"),
        (
            image,
            "$i->setImageFormat('tiff'); $i->getImageBlob();",
            "getImageBlob",
        ),
        (schema, "$t->string()->default(5);", "needs PHP"),
        (schema, "$t->number()->default('7');", "needs PHP"),
        (schema, "$t->integer()->min(1.5);", "needs PHP"),
        (schema, "$t->integer()->default('abc');", "needs PHP"),
        (schema, "$t->array()->default('x');", "needs PHP"),
        (schema, "$t->boolean()->default(null);", "needs PHP"),
        (xml, "collect($x->b)->count();", "SimpleXMLElement"),
        (xml, "count([...$x->b]);", "SimpleXMLElement"),
        (xml, "max(...$x->b);", "SimpleXMLElement"),
        (
            "",
            &opis(r#"{"properties":{"b":7}}"#, "(object) []"),
            "JSON schema",
        ),
        (
            "",
            &opis(r#"{"if":{"type":"string"},"then":5}"#, "1"),
            "JSON schema",
        ),
        (
            "",
            &opis(r#"{"if":{"type":"string"},"else":5}"#, "'x'"),
            "JSON schema",
        ),
        (
            "$e = new \\RuntimeException('x');",
            "clone $e;",
            "a clone of",
        ),
    ] {
        let (before, last) = step
            .trim_end_matches(';')
            .rsplit_once("; ")
            .unwrap_or(("", step.trim_end_matches(';')));
        let code =
            format!("(function (string $dir) {{ {made} {before}; return {last}; }})($dir)\0dir");
        let given = format!(
            "{:?}",
            rust_backend::php(&code, vec![text(dir.to_str().unwrap())])
        );
        if !given.contains("needs PHP") || !given.contains(why) {
            taken.push(format!("{step}: {given}"));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(taken.is_empty(), "{}", taken.join("\n"));
}

/// A copy has the same properties and is another object, which changes alone.
#[test]
fn a_clone_is_another_object() {
    let code = r#"json_encode((function () {
        $one = (object) ['a' => 1, 'in' => (object) ['b' => 1]];
        $two = clone $one;
        $two->a = 2;
        $two->in->b = 3;
        $list = new ArrayObject([1]);
        $more = clone $list;
        $more[] = 2;
        $type = (new \Illuminate\JsonSchema\JsonSchemaTypeFactory)->string();
        $named = (clone $type)->title('x');

        return [$one, $two, $one === $two, $two->in === $one->in, $one == clone $one, count($list), count($more), $type->toArray(), $named->toArray(), $type instanceof \Illuminate\JsonSchema\Types\Type, $type instanceof \Illuminate\JsonSchema\Types\IntegerType];
    })())"#;
    assert_eq!(
        rust_backend::php(code, vec![]).unwrap(),
        text(
            r#"[{"a":1,"in":{"b":3}},{"a":2,"in":{"b":3}},false,true,true,1,2,{"type":"string"},{"title":"x","type":"string"},true,false]"#
        )
    );
}

/// What a program leaves running keeps its output open, and PHP doesn't wait for it.
#[test]
fn a_program_ends_without_what_it_leaves_in_the_background() {
    let run = |line: &str, limit: Option<u64>| {
        let began = std::time::Instant::now();
        let mut command = std::process::Command::new("sh");
        command.args(["-c", line]);
        let limit = limit.map(std::time::Duration::from_secs);
        let ended = rust_backend::finish(&mut command, b"in".to_vec(), limit).unwrap();
        (
            ended.map(|ended| (ended.stdout, ended.stderr)),
            began.elapsed(),
        )
    };
    for limit in [None, Some(5)] {
        let (said, took) = run("sleep 20 & cat; echo no >&2", limit);
        assert_eq!(said, Some((b"in".to_vec(), b"no\n".to_vec())));
        assert!(took.as_secs() < 10, "{took:?}");
    }
    // More than a pipe holds, all of it before the end.
    let (said, _) = run("sleep 20 & head -c 3000000 /dev/zero", None);
    assert_eq!(said.unwrap().0.len(), 3_000_000);
    // One that doesn't stop, silent or not, has its time limit.
    for line in ["exec sleep 20", "exec yes"] {
        let (said, took) = run(line, Some(1));
        assert!(said.is_none() && took.as_secs() < 10, "{line}: {took:?}");
    }
}

/// The checksum is that of ImageMagick 7.1, and the sizes are those that PHP reads.
#[test]
fn a_picture_has_the_grey_and_the_size_of_php() {
    let code = r#"(function () {
        $made = function (string $format, string $colour) {
            $image = new \Imagick;
            $image->newPseudoImage(90, 70, "xc:$colour");
            $image->setImageFormat($format);
            $image->setImageCompressionQuality(85);

            return $image->getImageBlob();
        };

        return json_encode([md5($made('jpeg', 'grey')), strlen($made('tiff', 'gray'))]);
    })()"#;
    assert_eq!(
        rust_backend::php(code, vec![]).unwrap(),
        text(r#"["70590fc06260b5cc14ce96dbf8b54f58",12770]"#)
    );
    let little = b"II*\0\x08\0\0\0\x02\0\0\x01\x03\0\x01\0\0\0\x5a\0\0\0\x01\x01\x04\0\x01\0\0\0\x46\0\0\0\0\0\0\0";
    let big = b"MM\0*\0\0\0\x08\0\x02\x01\0\0\x03\0\0\0\x01\0\x5a\0\0\x01\x01\0\x01\0\0\0\x01\x46\0\0\0\0\0\0\0";
    for (file, php) in [
        (
            &little[..],
            r#"{"0":90,"1":70,"2":7,"3":"width=\"90\" height=\"70\"","mime":"image/tiff"}"#,
        ),
        (
            &big[..],
            r#"{"0":90,"1":70,"2":8,"3":"width=\"90\" height=\"70\"","mime":"image/tiff"}"#,
        ),
        (&little[..8], "false"),
        (b"MM\0*", "false"),
    ] {
        let size = rust_backend::images::image_size(file).unwrap();
        assert_eq!(rust_backend::json_text(&size).unwrap(), php);
    }
}

#[test]
fn a_seed_gives_the_random_numbers_of_php() {
    let code = "(function () {
        mt_srand(20260906);
        $all = [mt_rand(), rand(1, 6), mt_rand(0, 6), mt_rand(0, 7), mt_rand(-5, 1000000), mt_rand(0, PHP_INT_MAX), mt_rand(1, 1 << 40), mt_rand(5, 5)];
        $list = range(1, 12);
        shuffle($list);
        $all[] = implode(',', $list);
        $all[] = 'abc'[array_rand([1, 2, 3])];
        for ($turn = 0; $turn < 700; $turn++) {
            $last = mt_rand(0, 99);
        }
        $all[] = $last;
        mt_srand(3);
        $all[] = mt_rand();

        return json_encode($all);
    })()";
    assert_eq!(
        rust_backend::php(code, vec![]).unwrap(),
        Value::from(
            r#"[1645087191,3,1,3,650438,5314731394149148704,399856493609,5,"6,11,9,5,1,8,2,4,3,12,10,7","c",73,1182829493]"#
        )
    );
}

#[test]
fn what_a_seed_does_not_say_is_no_value_of_php() {
    let said = |code: &str| {
        rust_backend::php(
            &format!("(function () {{ mt_srand(5); {code} }})()"),
            vec![],
        )
    };
    // Laravel shuffles without mt_rand(): the number is the first one of the seed.
    for shuffled in [
        "collect([1, 2, 3, 4, 5])->shuffle()",
        "Arr::shuffle([1, 2, 3, 4, 5])",
    ] {
        let code = format!(
            "$all = collect({shuffled})->sort()->values()->all(); return [$all, mt_rand()];"
        );
        assert_eq!(
            said(&code).unwrap(),
            list![list![1, 2, 3, 4, 5], 476726705],
            "{shuffled}"
        );
    }
    // Faker and an array that may have lost items draw other numbers than ours.
    for code in [
        "return fake()->numberBetween(1, 1000);",
        "return fake()->uuid();",
        "return fake()->unique()->word();",
        "$all = [1, 2, 3, 4, 5, 6, 7]; unset($all[2], $all[4]); return array_rand($all);",
        "return array_rand(['a' => 1, 'b' => 2]);",
    ] {
        let error = said(code).expect_err(code).to_string();
        assert!(error.contains("needs PHP"), "{code}: {error}");
    }
}

#[test]
fn preg_replace_takes_the_first_ones_only() {
    let made = rust_backend::php(
        "[preg_replace('/two/', '[$0]', 'two two two', 2), preg_replace('/two/', '1', 'two two', -1)]",
        Vec::new(),
    );
    assert_eq!(
        made.unwrap(),
        rust_backend::php("['[two] [two] two', '1 1']", Vec::new()).unwrap()
    );
}

/// The checksums and the variables are those of the file that PHPWord 1.5 wrote for the same calls.
#[test]
fn a_document_of_word_is_the_one_that_phpword_writes() {
    let path = std::env::temp_dir().join(format!("word_{}.docx", std::process::id()));
    let made = rust_backend::php(
        r#"(function (string $path) {
            $word = new \PhpOffice\PhpWord\PhpWord;
            $section = $word->addSection();
            $section->addText('Hola ${name} & ${0} é');
            $section->addHeader()->addText('H ${head}');
            $section->addFooter()->addText('F ${name}');
            $table = $section->addTable();
            $table->addRow();
            $table->addCell(2000, ['gridSpan' => 2])->addText('x ${row}');
            $table->addCell()->addText('y');
            $row = $table->addRow();
            $cell = $row->addCell(5000);
            $cell->addText('z');
            $cell->addText('');
            $row->addCell(10);
            $section->addTextBreak(2);
            $run = $section->addTextRun();
            $run->addText('one $');
            $run->addText('{broken}');
            $word->addSection()->addText('last');
            \PhpOffice\PhpWord\IOFactory::createWriter($word, 'Word2007')->save($path);

            return json_encode((new \PhpOffice\PhpWord\TemplateProcessor($path))->getVariables());
        })($path)"#,
        vec![Value::from(path.to_str().unwrap())],
    );
    let file = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        made.unwrap(),
        Value::from(r#"["name",0,"row","broken","head"]"#)
    );
    // The entries are stored as they are.
    let file = String::from_utf8_lossy(&file.unwrap()).into_owned();
    for (tag, sum) in [
        ("document", "221d9728588704c350d3959a4f555606"),
        ("hdr", "0924cf5227cfa4c86de61ad0f46d4f8f"),
        ("ftr", "19d161fc87c1a8951bb531cd5bf9646e"),
    ] {
        let start = file.find(&format!("<w:{tag} ")).unwrap();
        let start = file[..start].rfind("<?xml").unwrap();
        let close = format!("</w:{tag}>");
        let end = file.find(&close).unwrap() + close.len();
        assert_eq!(
            rust_backend::php("md5($xml)", vec![Value::from(&file[start..end])]).unwrap(),
            Value::from(sum),
            "{}",
            &file[start..end]
        );
    }
}

/// What Laravel 13 wrote for the same calls.
#[test]
fn a_type_of_a_json_schema_is_written_as_laravel_writes_it() {
    let written = rust_backend::php(
        r#"json_encode((function () {
                $schema = new \Illuminate\JsonSchema\JsonSchemaTypeFactory;
                $written = fn ($type) => $type->toArray();

                return array_map($written, [
                    $schema->string()->description('The plate')->min(4)->max(8)->pattern('^[A-Z]+$')->required(),
                    $schema->integer()->nullable()->min(0)->default(3)->enum([1, 2, 3]),
                    $schema->number()->multipleOf(0.5)->nullable()->nullable(false),
                    $schema->array()->items($schema->string()->format('uuid'))->unique()->max(5)->title('Ids'),
                    $schema->object(['id' => $schema->integer()->required(), 'on' => $schema->boolean()])->withoutAdditionalProperties(),
                    $schema->object(),
                ]);
            })(), JSON_UNESCAPED_SLASHES)"#,
        vec![],
    );
    assert_eq!(
        written.unwrap(),
        text(
            r#"[{"description":"The plate","minLength":4,"maxLength":8,"pattern":"^[A-Z]+$","type":"string"},{"default":3,"enum":[1,2,3],"minimum":0,"type":["integer","null"]},{"multipleOf":0.5,"type":"number"},{"title":"Ids","maxItems":5,"items":{"format":"uuid","type":"string"},"uniqueItems":true,"type":"array"},{"additionalProperties":false,"properties":{"id":{"type":"integer"},"on":{"type":"boolean"}},"type":"object","required":["id"]},{"type":"object"}]"#
        )
    );
}

/// The checksums are those of the pictures that ImageMagick 7.1 drew. One with noise is another one each time.
#[test]
fn a_picture_of_imagick_is_the_one_that_imagemagick_writes() {
    let drawn = |noise: &str, args: &str| {
        let code = format!(
            r#"(function (int $width, int $height, string $format, ?int $quality, bool $progressive, string $colour, bool $new) {{
                $image = new \Imagick;
                $new ? $image->newImage($width, $height, $colour) : $image->newPseudoImage($width, $height, "xc:$colour");
                {noise}
                $image->setImageFormat($format);
                if ($quality) {{
                    $image->setImageCompressionQuality($quality);
                }}
                if ($progressive) {{
                    $image->setInterlaceScheme(\Imagick::INTERLACE_PLANE);
                }}
                $blob = $image->getImageBlob();
                $same = $blob === $image->getImagesBlob();
                $image->clear();

                return $same ? [md5($blob), strlen($blob)] : null;
            }})({args})"#
        );
        rust_backend::php(&code, vec![])
    };
    for (args, sum) in [
        (
            "90, 70, 'jpeg', 85, false, 'gray', false",
            "aeb1bbd83d0fccff9137e209bf6ed56a",
        ),
        (
            "90, 70, 'jpeg', 40, false, 'gray90', false",
            "7a5df2367ff7a0354416ce190350c2ef",
        ),
        (
            "90, 70, 'jpeg', 100, false, 'white', false",
            "ffd92579195729ae7353f643a5f252f2",
        ),
        (
            "90, 70, 'jpeg', null, false, 'black', true",
            "201757eb4d757485868c599189f3e25d",
        ),
        (
            "90, 70, 'jpeg', null, false, 'gray', true",
            "b35c06af9b1b6e9da24e3389d02bcb4e",
        ),
        (
            "9000, 5000, 'jpeg', 85, false, 'gray', false",
            "34417731ccf84ee7dc2b9c6e70ef9b9f",
        ),
        (
            "16, 8, 'jpeg', 85, true, 'gray', false",
            "d8fd4c9f5c84c5df6d0413a57d811628",
        ),
        (
            "8, 8, 'jpeg', 85, true, 'gray', false",
            "3e860a6213ed7b680fc1ac1253c6585e",
        ),
        (
            "100, 60, 'jpeg', 60, true, 'gray90', false",
            "89da51b689d84111e6909f25ebe0c5ff",
        ),
        (
            "3000, 2000, 'jpeg', 85, true, 'gray', false",
            "b95397a903624ddb5a83f433daebc028",
        ),
        (
            "3000, 2000, 'jpeg', 100, true, 'white', false",
            "a8b70ba59b9b3faf2c9afcefe608347b",
        ),
        (
            "300, 200, 'tiff', 85, false, 'gray', false",
            "12cec5a9f1d202ff318609c9059d4427",
        ),
        (
            "3, 2, 'tiff', 100, false, 'gray90', false",
            "6a478eacdbe63a0df08fae4f52c4017b",
        ),
        (
            "30, 20, 'tiff', 85, false, 'white', false",
            "4a87a5599abc8de7138f77aecb043786",
        ),
        (
            "100, 100, 'tiff', 85, false, 'transparent', false",
            "dba6cf5bbe4c72e01f8564ff2681b1df",
        ),
    ] {
        let drawn = drawn("", args).unwrap();
        assert_eq!(drawn.get(&Value::from(0)).unwrap(), text(sum), "{args}");
    }
    // The size of those of ImageMagick: 25,041 and 151,039.
    for (noise, args, sizes) in [
        (
            "UNIFORM",
            "600, 400, 'jpeg', 95, false, 'gray', false",
            23_000..27_000,
        ),
        (
            "RANDOM",
            "600, 400, 'jpeg', 85, false, 'gray', false",
            148_000..154_000,
        ),
    ] {
        let noise = format!("$image->addNoiseImage(\\Imagick::NOISE_{noise});");
        let drawn = drawn(&noise, args).unwrap().get(&Value::from(1)).unwrap();
        assert!(
            matches!(drawn, Value::Int(size) if sizes.contains(&size)),
            "{args}: {drawn:?}"
        );
    }
    assert!(drawn("", "20, 20, 'heic', 85, false, 'gray', false").is_err());
    assert!(drawn("", "20, 20, 'jpeg', 85, false, 'red', false").is_err());
    assert!(drawn("", "3000, 2000, 'tiff', 85, false, 'gray', false").is_err());
}

/// The checksum is that of the text that PHPWord wrote for the same calls.
#[test]
fn a_document_of_word_has_its_title_and_its_pictures() {
    let folder = std::env::temp_dir().join(format!("pictures_{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let made = rust_backend::php(
        &format!(
            "{}\0folder",
            r##"(function (string $folder) {
            $image = new \Imagick;
            $image->newPseudoImage(300, 200, 'xc:gray');
            $image->setImageFormat('jpeg');
            file_put_contents("{$folder}/cover.jpg", $image->getImagesBlob());
            $word = new \PhpOffice\PhpWord\PhpWord;
            $word->getDocInfo()->setTitle('ab<c');
            $section = $word->addSection();
            $section->addText('P: ${name}');
            $section->addImage("{$folder}/cover.jpg", ['width' => 200]);
            $section->addImage("{$folder}/cover.jpg", ['width' => 200]);
            $section->addImage("{$folder}/cover.jpg");
            $section->addImage("{$folder}/cover.jpg", ['width' => 120, 'height' => 50]);
            $section->addHeader()->addText('H');
            \PhpOffice\PhpWord\IOFactory::createWriter($word, 'Word2007')->save("{$folder}/t.docx");
            $zip = new \ZipArchive;
            $zip->open("{$folder}/t.docx");
            $document = md5($zip->getFromName('word/document.xml'));
            preg_match_all('#Id="(\w+)"[^>]*Target="(media/[^"]+|header1.xml)"#', $zip->getFromName('word/_rels/document.xml.rels'), $parts);
            preg_match('#<dc:title>.*</dc:title>#', $zip->getFromName('docProps/core.xml'), $title);
            $same = $zip->getFromName('word/media/section_image1.jpg') === $image->getImagesBlob();
            $zip->addFromString('word/document.xml', 'new');

            return json_encode([$document, $parts[1], $parts[2], $title[0], $same, $zip->getFromName('word/document.xml'), $zip->getFromName('none')], JSON_UNESCAPED_SLASHES);
        })($folder)"##
        ),
        vec![Value::from(folder.to_str().unwrap())],
    );
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(
        made.unwrap(),
        text(
            r#"["b330ce1e5416ce264f16210a140bc945",["rId7","rId8"],["media/section_image1.jpg","header1.xml"],"<dc:title>ab&lt;c</dc:title>",true,"new",false]"#
        )
    );
}

/// Each row is what `MessageSelector::choose()` of Laravel 13 answered for that line, number and language.
#[test]
fn a_number_takes_its_form_of_a_line() {
    for (line, number, locale, want) in [
        ("one thing|many things", Value::Int(1), "en", "one thing"),
        ("one thing|many things", Value::Int(0), "en", "many things"),
        ("one thing|many things", Value::Int(-1), "es", "one thing"),
        ("one thing|many things", Value::Int(0), "fr", "one thing"),
        (
            "one thing|many things",
            Value::Float(1.5),
            "en",
            "many things",
        ),
        (
            "{0} none|{1} one|[2,*] :count of them",
            Value::Int(0),
            "en",
            "none",
        ),
        (
            "{0} none|{1} one|[2,*] :count of them",
            Value::Int(7),
            "en",
            ":count of them",
        ),
        (
            "[*,0] none |[1,3] some|[4,*] many",
            Value::Int(-4),
            "en",
            "none",
        ),
        (
            "[*,0] none |[1,3] some|[4,*] many",
            Value::Int(3),
            "en",
            "some",
        ),
        ("{5} five|other", Value::Int(1), "en", " five"),
        ("{5} five|other", Value::Int(2), "en", "other"),
        ("a|b|c", Value::Int(3), "pl", "b"),
        ("a|b|c", Value::Int(13), "pl", "c"),
        ("a|b|c", Value::Int(21), "ru", "a"),
        ("a|b|c", Value::Int(11), "ru", "c"),
        ("a|b|c", Value::Int(4), "cs", "b"),
        ("only", Value::Int(9), "en", "only"),
        ("a|b", Value::Int(9), "ja", "a"),
    ] {
        assert_eq!(
            rust_backend::form_for(line, &number, locale).unwrap(),
            want,
            "{line} {number:?} {locale}"
        );
    }
}

/// The package hands the array to the `fromArray()` of the class, which here takes the older name of a property too.
#[test]
fn a_data_class_makes_itself_of_an_array_in_its_own_way() {
    for (given, want) in [
        ("['words_of' => 'late']", r#"{"wordsOf":"late"}"#),
        (
            "['wordsOf' => 'late', 'more' => 1]",
            r#"{"wordsOf":"late"}"#,
        ),
        ("['words_of' => 3]", r#"{"wordsOf":null}"#),
    ] {
        let made = evaluated_json(&format!("\\App\\Data\\Told::from({given})->toArray()"));
        assert_eq!(made.as_deref(), Ok(want), "{given}");
    }
    // The package gives it an array of a column, and reads a text that the test gives in another way.
    let why = evaluated_json(r#"\App\Data\Told::from('{"words_of":"late"}')"#).unwrap_err();
    assert!(why.contains("needs PHP"), "{why}");
    let column =
        rust_backend::laravel_data::read("App\\Data\\Told", &text(r#"{"words_of":"late"}"#));
    let given = rust_backend::php("\\App\\Data\\Told::from(['words_of' => 'late'])", vec![]);
    let parts = |made: &Value| rust_backend::plain_object(made).unwrap();
    assert_eq!(parts(&column.unwrap().unwrap()), parts(&given.unwrap()));
}

/// The cast of the package gives the value to the enum, where PHP makes a number of a text. `new` makes no case at all.
#[test]
fn a_data_class_finds_a_case_by_a_value_of_another_type() {
    for given in ["1", "'1'", "1.0", "true"] {
        let made = evaluated_json(&format!(
            "\\App\\Data\\Graded::from(['level' => {given}])->toArray()"
        ));
        assert_eq!(made.as_deref(), Ok(r#"{"level":1,"name":null}"#), "{given}");
    }
    for refused in [
        "\\App\\Data\\Graded::from(['level' => '3'])",
        "\\App\\Data\\Graded::from(['level' => 'x'])",
        "new \\App\\Data\\Graded('1', 'a')",
    ] {
        let why = evaluated_json(refused).unwrap_err();
        assert!(!why.contains("needs PHP"), "{refused}: {why}");
    }
    let twice = "(function () { try { return new \\App\\Data\\Graded(1, level: 2); } catch (\\Error $error) { return $error->getMessage(); } })()";
    assert_eq!(
        evaluated_json(twice).as_deref(),
        Ok(r#""Named parameter $level overwrites previous argument""#)
    );
}

/// A column whose cast is the package's list of data objects.
#[test]
fn a_column_keeps_a_list_of_data_objects() {
    use rust_backend::laravel_data::{items_to_array, read, stored};
    let cast = "Spatie\\LaravelData\\DataCollection:App\\Data\\Told";
    let json = |value: Value| {
        rust_backend::string(&rust_backend::function("json_encode", vec![value]).unwrap()).unwrap()
    };
    let list = rust_backend::php(
        "[['words_of' => 'a', 'more' => 1], \\App\\Data\\Told::from(['wordsOf' => 'b'])]",
        Vec::new(),
    )
    .unwrap();
    let kept = stored(cast, &list).unwrap().unwrap();
    let want = r#"[{"wordsOf":"a"},{"wordsOf":"b"}]"#;
    assert_eq!(rust_backend::string(&kept).unwrap(), want);
    let given = read(cast, &kept).unwrap().unwrap();
    assert_eq!(json(items_to_array(given).unwrap()), want);
    assert_eq!(read(cast, &Value::Null).unwrap(), Some(Value::Null));
    let or_none = format!("{cast},default");
    assert_eq!(json(read(&or_none, &Value::Null).unwrap().unwrap()), "[]");
    assert!(stored(cast, &Value::Int(1)).is_err());
}

#[test]
fn what_php_says_of_its_values_and_a_property_changed_by_one() {
    for (code, want) in [
        (
            r#"var_export(['a' => 1.0, 3 => [true, null, 'x\\y\'z', []], 'f' => 0.1 + 0.2, 'n' => -1.5e30], true)"#,
            r#""array (\n  'a' => 1.0,\n  3 => \n  array (\n    0 => true,\n    1 => NULL,\n    2 => 'x\\\\y\\'z',\n    3 => \n    array (\n    ),\n  ),\n  'f' => 0.30000000000000004,\n  'n' => -1.5E+30,\n)""#,
        ),
        ("enum_exists('App\\Enums\\Status')", "true"),
        // What the adapter's functions say of a dynamic step.
        ("offsetValue(['a' => ['b' => 1]], 'a')", r#"{"b":1}"#),
        ("asClosure(fn ($n) => $n + 1)(2)", "3"),
        ("escapeshellarg(\"it's\")", r#""'it'\\''s'""#),
        (
            "array_keys(get_object_vars(\\App\\Data\\Told::from([])))",
            r#"["wordsOf"]"#,
        ),
        (
            "(function () { $of = new class { public int $n = 0; public function next(): string { ++$this->n; return 't-' . (++$this->n) . '-' . $this->n; } };
              return [$of->next(), $of->next(), $of->n]; })()",
            r#"["t-2-2","t-4-4",4]"#,
        ),
    ] {
        assert_eq!(evaluated_json(code).as_deref(), Ok(want), "{code}");
    }
}

/// The command must not ask for the password at the terminal, and PHP gives false.
#[test]
fn a_key_with_a_password_is_read_only_with_it() {
    let made = std::process::Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-aes256",
            "-pass",
            "pass:open",
        ])
        .output()
        .unwrap();
    let pem = text(&String::from_utf8(made.stdout).unwrap());
    let read = "[openssl_pkey_get_private($pem) === false, openssl_pkey_get_private($pem, 'shut') === false, openssl_pkey_get_private($pem, 'open') === false]";
    assert_eq!(
        rust_backend::php(read, vec![pem]).unwrap(),
        list![true, true, false]
    );
}

/// The keys and the certificates of a test, with what PHP's OpenSSL answers of them.
#[test]
fn a_test_makes_its_keys_and_certificates() {
    let made = r#"$key = openssl_pkey_new(['private_key_bits' => 2048, 'private_key_type' => OPENSSL_KEYTYPE_RSA]);
        $request = openssl_csr_new(['commonName' => 'Añil, "x" $ S.L.', 'countryName' => 'ES'], $key);
        $signed = openssl_csr_sign($request, null, $key, 365, ['digest_alg' => 'sha256'], 123456789012345678);
        openssl_x509_export($signed, $pem);"#;
    for (code, want) in [
        (
            "$of = openssl_x509_parse($pem); return [$of['subject'], $of['issuer'] === $of['subject'], $of['serialNumber'], $of['serialNumberHex'], $of['validTo_time_t'] - $of['validFrom_time_t']];",
            r#"[{"CN":"Añil, \"x\" $ S.L.","C":"ES"},true,"123456789012345678","01B69B4BA630F34E",31536000]"#,
        ),
        (
            "openssl_sign('x', $signature, $key, OPENSSL_ALGO_SHA256); $public = openssl_pkey_get_details($key)['key'];
             return [openssl_verify('x', $signature, $public, OPENSSL_ALGO_SHA256), openssl_verify('y', $signature, $public, OPENSSL_ALGO_SHA256)];",
            "[1,0]",
        ),
        (
            "$ok = openssl_pkcs12_export($signed, $bundle, $key, 'a'); openssl_pkcs12_read($bundle, $read, 'a'); openssl_pkey_export($key, $private);
             return [$ok, array_keys($read), $read['cert'] === $pem, $read['pkey'] === $private, openssl_pkcs12_read($bundle, $none, 'b')];",
            r#"[true,["cert","pkey"],true,true,false]"#,
        ),
        (
            "$details = openssl_pkey_get_details(openssl_pkey_new(['private_key_type' => OPENSSL_KEYTYPE_EC, 'curve_name' => 'prime256v1']));
             return [$details['bits'], $details['type'], openssl_x509_parse('none'), openssl_pkey_get_private('none'), openssl_pkey_get_details($key)['bits']];",
            "[256,3,false,false,2048]",
        ),
        (
            "openssl_sign('x', $signature, $key, OPENSSL_ALGO_SHA256); $public = openssl_pkey_get_public($pem);
             return [openssl_verify('x', $signature, $pem, OPENSSL_ALGO_SHA256), openssl_verify('x', $signature, $signed, OPENSSL_ALGO_SHA256), openssl_verify('x', $signature, $public, OPENSSL_ALGO_SHA256), openssl_verify('x', $signature, $key, OPENSSL_ALGO_SHA256)];",
            "[1,1,1,false]",
        ),
        // The way in which a translated step calls them.
        (
            "[$ok, $signature] = \\PestRustUnit\\FixtureCertificates::run('openssl_sign', ['x', $key, OPENSSL_ALGO_SHA256]);
             $public = \\PestRustUnit\\FixtureCertificates::run('openssl_pkey_get_details', [$key])['key'];
             return [$ok, \\PestRustUnit\\FixtureCertificates::run('openssl_verify', ['x', $signature, $public, OPENSSL_ALGO_SHA256])];",
            "[true,1]",
        ),
        (
            "$pair = sodium_crypto_sign_keypair(); $secret = sodium_crypto_sign_secretkey($pair);
             return [strlen($pair), strlen($secret), substr($secret, 32) === sodium_crypto_sign_publickey($pair)];",
            "[96,64,true]",
        ),
        // The third example of RFC 8032, and its second. The first signs nothing, which OpenSSL 3.0 can't do.
        (
            "$sign = fn (string $data, string $secret, string $public) => bin2hex(sodium_crypto_sign_detached(hex2bin($data), hex2bin($secret . $public)));
             return [$sign('af82', 'c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7', 'fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025'),
                 $sign('72', '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb', '3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c')];",
            r#"["6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a","92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"]"#,
        ),
    ] {
        let php = format!("json_encode((function () {{ {made} {code} }})(), JSON_UNESCAPED_UNICODE)");
        let given = match rust_backend::php(&php, Vec::new()).unwrap() {
            Value::Text(text) => String::from_utf8(text).unwrap(),
            other => panic!("{other:?}"),
        };
        assert_eq!(given, want, "{code}");
    }
}

/// A serial number of 128 bits or more is in hexadecimal.
#[test]
fn a_certificate_has_its_serial_number_as_php_writes_it() {
    for (certificate, serial) in [
        (
            "MIIBPzCB56ADAgECAgkBAAAAAAAAAAAwCgYIKoZIzj0EAwIwDDEKMAgGA1UEAwwBeDAeFw0yNzAxMDEwMTIzNThaFw0zNjEyMjkwMTIzNThaMAwxCjAIBgNVBAMMAXgwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAATSYbbZpRzE8MJuHc3RTztTQRu53TzXH1+L2bVpbcfiab/p4yyvtTbQVEQ49v7tZzC57MjCH5sVF4m9LOOzcSElozIwMDAdBgNVHQ4EFgQU8FiB6w5o3A/yFs3qHzJXBJfcP+MwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNHADBEAiAAou3nFy1+TapklXs0IVJBUQ1M7enFueCIE1EXz/G1FAIgDq4fSb697AasHveZYRWITfnGuMNz82wLx81AiVD0+i8=",
            "18446744073709551616",
        ),
        (
            "MIIBSDCB7qADAgECAhB/////////////////////MAoGCCqGSM49BAMCMAwxCjAIBgNVBAMMAXgwHhcNMjcwMTAxMDEyMzU4WhcNMzYxMjI5MDEyMzU4WjAMMQowCAYDVQQDDAF4MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE0mG22aUcxPDCbh3N0U87U0Ebud081x9fi9m1aW3H4mm/6eMsr7U20FREOPb+7WcwuezIwh+bFReJvSzjs3EhJaMyMDAwHQYDVR0OBBYEFPBYgesOaNwP8hbN6h8yVwSX3D/jMA8GA1UdEwEB/wQFMAMBAf8wCgYIKoZIzj0EAwIDSQAwRgIhAJwunD8R5vwApPMbOS3+jHmVg8RwoypdW0YHI4pI3P/4AiEApVdOjIGo8MrEn5xpyuIO7SG8Fnuq3M904P5hsU+Xi6c=",
            "170141183460469231731687303715884105727",
        ),
        (
            "MIIBSTCB76ADAgECAhEAgAAAAAAAAAAAAAAAAAAAADAKBggqhkjOPQQDAjAMMQowCAYDVQQDDAF4MB4XDTI3MDEwMTAxMjM1OFoXDTM2MTIyOTAxMjM1OFowDDEKMAgGA1UEAwwBeDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABNJhttmlHMTwwm4dzdFPO1NBG7ndPNcfX4vZtWltx+Jpv+njLK+1NtBURDj2/u1nMLnsyMIfmxUXib0s47NxISWjMjAwMB0GA1UdDgQWBBTwWIHrDmjcD/IWzeofMlcEl9w/4zAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0kAMEYCIQCG2nUXaKWCKvs2G6ZeFWeWO1tNC2SikSjjkWfFu0umTgIhAKppXfRHy6Y9W1SgCO/GTfVwvQNLmLxMeCrSHh/dOW2R",
            "0x80000000000000000000000000000000",
        ),
    ] {
        let pem =
            format!("-----BEGIN CERTIFICATE-----\n{certificate}\n-----END CERTIFICATE-----\n");
        let given = rust_backend::php(
            "openssl_x509_parse($pem)['serialNumber']",
            vec![Value::from(pem.as_str())],
        );
        assert_eq!(given.unwrap(), Value::from(serial));
    }
}

/// The signature of a file, which PHP takes as its own: it verifies, and is as long as the one that PHP makes.
#[test]
fn a_test_signs_a_file() {
    let folder = std::env::temp_dir().join(format!("laravel-test-cms-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("content"), "one\ntwo\r\n\0\u{e9}").unwrap();
    let at = text(&folder.to_string_lossy());
    let code = r#"(function () use ($at) {
        $key = openssl_pkey_new(['private_key_bits' => 2048, 'private_key_type' => OPENSSL_KEYTYPE_RSA]);
        $signed = openssl_csr_sign(openssl_csr_new(['commonName' => 'A'], $key), null, $key, 365, ['digest_alg' => 'sha256'], 7);
        openssl_pkey_export($key, $private);
        file_put_contents("$at/key", $private);
        $more = openssl_csr_sign(openssl_csr_new(['commonName' => 'B'], $key), null, $key, 365, ['digest_alg' => 'sha256'], 8);
        openssl_x509_export_to_file($more, "$at/more");
        $detached = OPENSSL_CMS_DETACHED | OPENSSL_CMS_BINARY;
        return [
            openssl_x509_export_to_file($signed, "$at/cert"),
            openssl_cms_sign("$at/content", "$at/alone", $signed, $key, [], $detached, OPENSSL_ENCODING_DER),
            openssl_cms_sign("$at/content", "$at/others", $signed, $key, [], $detached, OPENSSL_ENCODING_DER, "$at/more"),
            openssl_cms_sign("$at/content", "$at/whole", $signed, $key, null, OPENSSL_CMS_BINARY, OPENSSL_ENCODING_PEM),
            openssl_cms_sign("$at/none", "$at/refused", $signed, $key, [], $detached, OPENSSL_ENCODING_DER),
            openssl_cms_sign("$at/content", "$at/refused", $signed, $key, [], $detached, OPENSSL_ENCODING_DER, "$at/none"),
        ];
    })()"#;
    assert_eq!(
        rust_backend::php(&format!("{code}\0at"), vec![at]).unwrap(),
        list![true, true, true, true, false, false]
    );
    // Outside of the files of the test nothing is written.
    let read = |name: &str| text(&std::fs::read_to_string(folder.join(name)).unwrap());
    for step in [
        "openssl_x509_export_to_file($cert, '/usr/local/refused.pem')",
        "openssl_cms_sign(\"$at/content\", '/usr/local/refused.p7s', $cert, $key, [], OPENSSL_CMS_BINARY, OPENSSL_ENCODING_DER)",
        "(new \\PhpOffice\\PhpWord\\PhpWord)->save('/usr/local/refused.docx')",
    ] {
        let given = vec![text(&folder.to_string_lossy()), read("cert"), read("key")];
        let made = rust_backend::php(&format!("{step}\0at\0cert\0key"), given);
        let said = format!("{made:?}");
        assert!(said.contains("not a file of the test"), "{step}: {said}");
    }
    let php = std::process::Command::new("php")
        .args(["-d", "display_errors=0", "-r", r#"
            $at = $argv[1];
            [$cert, $key] = [file_get_contents("$at/cert"), file_get_contents("$at/key")];
            $detached = OPENSSL_CMS_DETACHED | OPENSSL_CMS_BINARY;
            $size = function (int $flags, int $encoding, ?string $others = null) use ($at, $cert, $key) {
                openssl_cms_sign("$at/content", "$at/php", $cert, $key, [], $flags, $encoding, $others);
                return strlen(file_get_contents("$at/php"));
            };
            $valid = fn (string $of) => openssl_cms_verify("$at/content", $detached | OPENSSL_CMS_NOVERIFY, null, [], null, null, null, "$at/$of", OPENSSL_ENCODING_DER);
            echo json_encode([
                $valid('alone'), $valid('others'),
                // The ciphers that a signature lists are those of each OpenSSL: its size says nothing by itself.
                filesize("$at/others") - filesize("$at/alone") === $size($detached, OPENSSL_ENCODING_DER, "$at/more") - $size($detached, OPENSSL_ENCODING_DER),
                openssl_cms_verify("$at/whole", OPENSSL_CMS_BINARY | OPENSSL_CMS_NOVERIFY, null, [], null, "$at/back", null, null, OPENSSL_ENCODING_PEM),
                file_get_contents("$at/back") === file_get_contents("$at/content"),
            ]);"#, "--"])
        .arg(&folder)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(
        String::from_utf8(php.stdout).unwrap(),
        "[true,true,true,true,true]"
    );
}

/// A search by the name of one row finds others too when two rows have the same one. Faker gives two
/// equal companies one time in 25,000, and never one name within another of its kind.
#[test]
fn fake_values_are_as_many_as_those_of_faker() {
    let drawn = |formatter: &str, at_least: usize| {
        let values: std::collections::HashSet<String> = (0..300)
            .map(|_| {
                let value = rust_backend::php(&format!("fake()->{formatter}()"), vec![]).unwrap();
                rust_backend::string(&value).unwrap().to_lowercase()
            })
            .collect();
        assert!(
            values.len() >= at_least,
            "{formatter}: {} of 300",
            values.len()
        );
        values
    };
    for formatter in ["company", "name", "city", "streetName", "jobTitle"] {
        drawn(formatter, 285);
    }
    drawn("firstName", 270);
    drawn("country", 100);
    for names in [drawn("lastName", 180), drawn("word", 80)] {
        for name in &names {
            let within = names.iter().filter(|other| other.contains(name.as_str()));
            assert_eq!(within.count(), 1, "{name} is within another");
        }
    }
}

#[test]
fn a_model_is_of_the_classes_that_it_extends_and_implements() {
    let is = |class: &str| {
        rust_backend::php(
            &format!("(new \\App\\Models\\Post) instanceof {class}"),
            vec![],
        )
        .unwrap()
    };
    for class in [
        "\\App\\Models\\Post",
        "\\Illuminate\\Database\\Eloquent\\Model",
        "\\App\\Contracts\\Told",
    ] {
        assert_eq!(is(class), Bool(true), "{class}");
    }
    for class in [
        "\\App\\Models\\Author",
        "\\App\\Models\\Model",
        "\\Countable",
    ] {
        assert_eq!(is(class), Bool(false), "{class}");
    }
}

/// The order of the rows of a model by its key is that of the ids that PHP gives it.
#[test]
fn a_new_key_is_the_uuid_that_the_model_makes() {
    let made = |kind: &'static str| {
        let info = rust_backend::ModelInfo {
            key_type: kind,
            ..*rust_backend::info("App\\Models\\Post").unwrap()
        };
        (0..50)
            .map(|_| rust_backend::unique_id(&info))
            .collect::<Option<Vec<String>>>()
    };
    for (kind, version) in [("uuid", b'7'), ("ordered uuid", b'4')] {
        let keys = made(kind).unwrap();
        assert!(keys.is_sorted(), "{keys:?}");
        assert!(keys.iter().all(|key| key.as_bytes()[14] == version));
    }
    let time = std::time::UNIX_EPOCH.elapsed().unwrap().as_micros() / 10;
    let first = made("ordered uuid").unwrap()[0].replace('-', "");
    let ticks = u128::from_str_radix(&first[..12], 16).unwrap();
    assert!(ticks.abs_diff(time) < 100_000 * 60, "{first}");
    assert!(
        made("uuid4")
            .unwrap()
            .iter()
            .all(|key| key.as_bytes()[14] == b'4')
    );
    assert_eq!(made("int"), None);
}

#[test]
fn the_name_of_a_column_is_kept_once() {
    let [first, again] = [(); 2].map(|()| rust_backend::kept("title".to_owned()));
    assert!(std::ptr::eq(first, again));
}

/// What a response asserts in setUp() doesn't make up for a body without assertions.
#[test]
fn the_body_of_a_test_has_checks_of_its_own() {
    let checks = Checks::default();
    asserted();
    let setup = body_starts(&checks);
    assert_eq!(setup, 1);
    assert_eq!(
        finish_checks("a_case", &checks, setup).map_err(|error| error.to_string()),
        Err("test body executed no checks".to_owned())
    );
    asserted();
    finish_checks("a_case", &checks, setup).unwrap();
    assert_eq!(checks.get(), 2);
}

#[test]
fn unique_values_of_faker_end_where_its_own_do() {
    let php = |code: &str| rust_backend::php(code, vec![]);
    let needs_php = |code: &str| {
        let why = php(code).unwrap_err().to_string();
        assert!(why.contains("needs PHP"), "{code}: {why}");
    };
    for _ in 0..200 {
        for (code, pattern) in [
            ("numerify('%')", "[1-9]"),
            ("lexify('%')", "%"),
            ("numerify()", "\\d{3}"),
            ("lexify()", "[a-z]{4}"),
            ("bothify()", "\\d\\d [a-z]{2}"),
        ] {
            let matched = php(&format!("preg_match('/^{pattern}$/', fake()->{code})"));
            assert_eq!(matched.unwrap(), Int(1), "{code}");
        }
    }
    // Each is another value, or this fails.
    let differ = |code: &str, count: usize| {
        let mut made = Vec::new();
        for _ in 0..count {
            let value = php(code).unwrap();
            assert!(!made.contains(&value), "{code}: {value:?}");
            made.push(value);
        }
        made
    };
    let ends = |call: &str| {
        let code = format!(
            "(function () {{ try {{ return {call}; }} catch (\\OverflowException $e) {{ return $e->getMessage(); }} }})()"
        );
        assert_eq!(
            php(&code).unwrap(),
            text("Maximum retries of 10000 reached without finding a unique value"),
            "{call}"
        );
    };
    for (code, count) in [
        ("fake()->unique()->numerify('%')", 9),
        ("fake()->unique()->numerify('%#')", 90),
        ("fake()->unique()->randomElement(['a', 'b'])", 2),
    ] {
        differ(code, count);
        ends(code);
    }
    let both = differ("fake()->unique()->randomElement([1, '1'])", 2);
    assert!(both.contains(&Int(1)) && both.contains(&text("1")));
    for (code, count) in [
        ("fake()->unique()->regexify('[AB]?')", 3),
        ("fake()->unique()->word()", 180),
        ("fake()->unique()->sentence(1)", 180),
    ] {
        differ(code, count);
        needs_php(code);
    }
    let short = "fake()->unique()->text(5)";
    while php(short).is_ok() {}
    needs_php(short);
    differ("fake()->unique()->name()", 400);
}

/// A class of the application waits for the project to register it. One of a package or of PHP itself needs PHP.
#[test]
fn a_class_that_nobody_registered_needs_no_php() {
    use rust_backend::Refusal;
    let said = |code: &str| {
        rust_backend::php(code, vec![])
            .map(|_| ())
            .unwrap_err()
            .to_string()
    };
    let lacks = r"the application in Rust lacks the class App\Services\Ledger: register it in the project's helpers";
    for (code, asked) in [
        (r"resolve(\App\Services\Ledger::class)", "resolve(Ledger)"),
        (r"app(\App\Services\Ledger::class)", "resolve(Ledger)"),
        (
            r"app(\App\Services\Ledger::class, ['year' => 2026])",
            "resolve(Ledger, [...])",
        ),
        (r"new \App\Services\Ledger(1)", "new Ledger"),
        (r"\App\Services\Ledger::open()", "Ledger::open()"),
        // No exception of PHP, which a catch of the test would take.
        (
            r"(function () { try { new \App\Services\Ledger(1); } catch (Throwable $e) { return 1; } })()",
            "new Ledger",
        ),
    ] {
        let said = said(code);
        assert_eq!(said, format!("{lacks} ({asked})"), "{code}");
        assert_eq!(rust_backend::refusal_of(&said), Some(Refusal::Class));
        assert_eq!(rust_backend::skipped_php(&said), "");
    }
    for code in [
        r"resolve(\Vendor\Billing\Ledger::class)",
        r"new \Vendor\Billing\Ledger(1)",
        r"\Vendor\Billing\Ledger::open()",
        r"new \SplObjectStorage",
    ] {
        let said = said(code);
        assert_eq!(
            rust_backend::refusal_of(&said),
            Some(Refusal::Php),
            "{said}"
        );
    }
    assert_eq!(
        rust_backend::refusal_of(&format!("needs PHP (it stops at {lacks} (new Ledger))")),
        Some(Refusal::Php)
    );
}

/// Each as laravel/mcp has it: `Response`, `ResponseFactory` and `Server/Content/Text`.
#[test]
fn a_tool_of_mcp_answers_a_response() {
    let run = |code: &str| rust_backend::php(code, vec![]);
    let response = r"\Laravel\Mcp\Response";
    for (code, wanted) in [
        ("(string) R::text('Hi.')->content()", text("Hi.")),
        ("R::text('Hi.')->isError()", Bool(false)),
        ("R::error('No.')->isError()", Bool(true)),
        ("'<'.R::error('No.')->content().'>'", text("<No.>")),
        (
            "(string) R::json(['a' => '/é', 'b' => [1]])->content()",
            text("{\"a\":\"/é\",\"b\":[1]}"),
        ),
        (
            "json_decode((string) R::json(['a' => 1])->content(), true)['a']",
            Int(1),
        ),
        (
            "R::structured(['a' => 1])->getStructuredContent()['a']",
            Int(1),
        ),
        (
            "(string) R::structured(['a' => 1])->responses()->first()->content()",
            text("{\"a\":1}"),
        ),
        ("R::text('Hi.') instanceof R", Bool(true)),
        (
            r"(new \Laravel\Mcp\Request(['task' => ['id' => 7]]))->get('task.id')",
            Int(7),
        ),
        (
            r"(new \Laravel\Mcp\Request(['id' => 7]))->get('other', 'none')",
            text("none"),
        ),
    ] {
        let code = code.replace("R::", &format!("{response}::"));
        let code = code.replace("instanceof R", &format!("instanceof {response}"));
        assert_eq!(run(&code).unwrap(), wanted, "{code}");
    }
    for code in ["R::image('x')", "R::text('Hi.')->role()"] {
        let error = run(&code.replace("R::", &format!("{response}::"))).unwrap_err();
        assert!(error.to_string().contains("needs PHP"), "{error}");
    }
}

#[test]
fn a_closure_has_its_static_variables() {
    // What PHP gives for each.
    for (code, php) in [
        (
            r#"$f = function () { static $n = 0; return ++$n; }; return [$f(), $f(), $f()];"#,
            r#"[1,2,3]"#,
        ),
        (
            r#"$make = function () { return function () { static $n = 0; return ++$n; }; }; $a = $make(); $b = $make(); return [$a(), $a(), $b()];"#,
            r#"[1,2,1]"#,
        ),
        (
            r#"$f = function () { static $n = 5; return ++$n; }; $f(); $g = $f->bindTo(new ArrayObject()); return [$g(), $g(), $f()];"#,
            r#"[7,8,7]"#,
        ),
        (
            r#"$f = function () { static $n; $n ??= 3; $n++; return $n; }; return [$f(), $f()];"#,
            r#"[4,5]"#,
        ),
        (
            r#"$f = function () { foreach ([1, 2] as $x) { static $seen = []; $seen[] = $x; } return $seen; }; $f(); return $f();"#,
            r#"[1,2,1,2]"#,
        ),
        (
            r#"$f = function () { static $n = 0; $n++; $g = function () { static $n = 10; return ++$n; }; return [$n, $g(), $g()]; }; $f(); return $f();"#,
            r#"[2,11,12]"#,
        ),
        (
            r#"$f = function () { static $n = 0; $n++; return fn () => $n; }; $a = $f(); $b = $f(); return [$a(), $b()];"#,
            r#"[1,2]"#,
        ),
        (
            r#"$n = 50; $f = function () use ($n) { static $m = 1; $m += $n; return $m; }; return [$f(), $f(), $n];"#,
            r#"[51,101,50]"#,
        ),
        (
            r#"$f = function (int $i) use (&$f) { static $n = 0; $n++; return $i > 0 ? $f($i - 1) : $n; }; return [$f(2), $f(0)];"#,
            r#"[3,4]"#,
        ),
        (
            r#"$o = new ArrayObject([3, 1]); $up = false; return $o->{$up ? "getFlags" : "count"}();"#,
            r#"2"#,
        ),
        (
            r#"$o = (object) ["a" => 1, "b" => 2]; return $o->{true ? "b" : "a"};"#,
            r#"2"#,
        ),
    ] {
        let given = rust_backend::php(
            &format!("json_encode((function () {{ {code} }})())"),
            vec![],
        );
        let given = given.map_err(|error| error.to_string());
        assert_eq!(given, Ok(text(php)), "{code}");
    }
    let given = rust_backend::php("(function () { global $n; return $n; })()", vec![]);
    assert!(given.is_err_and(|error| error.to_string().contains("needs PHP (global $n")));
}

#[test]
fn simplexml_reads_as_in_php() {
    let xml = r#"<?xml version="1.0"?><f:a xmlns:f="urn:f" v="1" f:w="2"><Head n="7">x<b>y</b>z</Head><L q="1"><D>uno</D></L><L q="2"><D>dos</D><D>tres</D></L><f:P>p</f:P><E/><N> 12.50 </N><C><![CDATA[a&b]]></C><!-- c --></f:a>"#;
    let asked = |code: &str| {
        let code = format!(
            "json_encode((function (string $xml) {{ $x = simplexml_load_string($xml); return {code}; }})($xml))"
        );
        rust_backend::php(&format!("{code}\0xml"), vec![text(xml)])
            .map_err(|error| error.to_string())
    };
    // What PHP gives for each.
    for (code, php) in [
        (r#"(string) $x->Head"#, r#""xz""#),
        (r#"(string) $x->L->D"#, r#""uno""#),
        (r#"(string) $x->L[1]->D[1]"#, r#""tres""#),
        (
            r#"[count($x), count($x->L), count($x->L[1]), count($x->L[1]->D), $x->L->count()]"#,
            r#"[6,2,2,2,2]"#,
        ),
        (
            r#"[isset($x->L), isset($x->Nope), isset($x->L[1]), isset($x->L[5]), isset($x->L->D), isset($x->L->Nope), isset($x['v']), isset($x['w'])]"#,
            r#"[true,false,true,false,true,false,true,false]"#,
        ),
        (
            r#"[$x->L[5], $x['nope'], $x->Nope ?? 'none', $x->Nope->Sub ?? 'none', $x->L->Nope ?? 'none']"#,
            r#"[null,null,"none","none","none"]"#,
        ),
        (
            r#"[(string) $x['v'], (string) $x->L[1]['q'], (string) $x->L['q']]"#,
            r#"["1","2","1"]"#,
        ),
        (
            r#"[(float) $x->N, (int) $x->N, (string) $x->N]"#,
            r#"[12.5,12," 12.50 "]"#,
        ),
        (r#"(string) $x->C"#, r#""a&b""#),
        (r#"[$x->getName(), $x->L->getName()]"#, r#"["a","L"]"#),
        (
            r#"[$x->E == '', $x->Head == 'xz', $x->L[0]->D.'!', (bool) $x->E]"#,
            r#"[true,true,"uno!",true]"#,
        ),
        (
            r#"array_map(fn ($l) => (string) $l->D, iterator_to_array($x->L, false))"#,
            r#"["uno","dos"]"#,
        ),
        (
            r#"array_map(fn ($l) => count($l), iterator_to_array($x->L))"#,
            r#"{"L":2}"#,
        ),
        (
            r#"(function () use ($x) { $r = []; foreach ($x->L as $k => $l) { $r[] = [$k, (string) $l['q'], count($l)]; } return $r; })()"#,
            r#"[["L","1",1],["L","2",2]]"#,
        ),
        (
            r#"(function () use ($x) { $r = []; foreach ($x as $k => $l) { $r[] = $k; } foreach ($x->L[1]->D as $l) { $r[] = (string) $l; } foreach ($x->L as $l) { foreach ($l as $d) { $r[] = (string) $d; } } return $r; })()"#,
            r#"["Head","L","L","E","N","C","dos","tres","uno","dos","tres"]"#,
        ),
        (
            r#"array_map(fn ($n) => (string) $n, $x->xpath("//D"))"#,
            r#"["uno","dos","tres"]"#,
        ),
        (r#"(string) $x->xpath("L[2]/D")[0]"#, r#""dos""#),
        (r#"(string) ($x->xpath("//Z")[0] ?? "")"#, r#""""#),
        (
            r#"[(string) $x->xpath("f:P")[0], (string) $x->L[1]->xpath("D")[1], (string) $x->xpath("//L/@q")[1]]"#,
            r#"["p","tres","2"]"#,
        ),
        (
            r#"[$x->registerXPathNamespace('g', 'urn:f'), (string) $x->xpath('//g:P')[0]]"#,
            r#"[true,"p"]"#,
        ),
        (
            r#"(string) (new SimpleXMLElement('<a><b>1</b></a>'))->b"#,
            r#""1""#,
        ),
        (r#"$x instanceof SimpleXMLElement"#, r#"true"#),
    ] {
        assert_eq!(asked(code), Ok(text(php)), "{code}");
    }
    for code in [
        r#"$x->Nope"#,
        r#"empty($x->E)"#,
        r#"json_encode($x->L)"#,
        r#"(array) $x->L"#,
        r#"$x->L == $x->L"#,
        r#"$x->children("f", true)"#,
        r#"$x->asXML()"#,
    ] {
        assert!(asked(code).is_err(), "{code}: {:?}", asked(code));
    }
}

#[test]
fn a_fault_of_soap_is_an_exception_with_its_own_properties() {
    // What PHP gives for each.
    for (code, php) in [
        (
            r#"(function () { $e = new SoapFault('HTTP 502', 'Bad'); return json_encode([$e->getMessage(), $e->getCode(), $e->faultcode, $e->faultstring, $e->faultactor, $e->detail, $e->getPrevious()]); })()"#,
            r#"["Bad",0,"HTTP 502","Bad",null,null,null]"#,
        ),
        (
            r#"(function () { try { throw new SoapFault('WSDL', 'x'); } catch (Exception $e) { return json_encode([$e instanceof SoapFault, $e instanceof Throwable, $e instanceof RuntimeException, $e::class]); } })()"#,
            r#"[true,true,false,"SoapFault"]"#,
        ),
    ] {
        let found = rust_backend::php(code, Vec::new()).map_err(|error| error.to_string());
        assert_eq!(found, Ok(text(php)), "{code}");
    }
}

#[test]
fn a_date_goes_to_the_second_of_a_timestamp() {
    let found = rust_backend::php(
        r#"(function () { $date = \Carbon\Carbon::parse('2026-03-04 05:06:07.5'); $other = $date->setTimestamp(1700000000); return json_encode([$date->getTimestamp(), $other->format('Y-m-d H:i:s.u'), $date->format('Y-m-d H:i:s.u')]); })()"#,
        Vec::new(),
    );
    assert_eq!(
        found.map_err(|error| error.to_string()),
        Ok(text(
            r#"[1700000000,"2023-11-14 22:13:20.000000","2023-11-14 22:13:20.000000"]"#
        ))
    );
}

/// The variable that a call writes belongs to the function, so the value given from outside is that of the other one.
#[test]
fn what_a_call_writes_in_a_function_is_not_taken_from_outside() {
    for body in [
        "preg_match('#(a)#', 'a', $found);",
        "$count = preg_match_all('#(a)#', 'a', $found);",
        "if (preg_match('#(a)#', 'a', $found)) { $letter = $found[1]; }",
        "parse_str('a=1', $found);",
        "str_replace('a', 'b', 'a', $found);",
    ] {
        let code = format!(
            "(function (string $given) {{ {body} return [$given, $found !== null]; }})($given)"
        );
        let read = rust_backend::php(&code, vec![Value::from("x")]).unwrap();
        assert_eq!(read, list![text("x"), Bool(true)], "{body}");
    }
}
