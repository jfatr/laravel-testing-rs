//! The data of a translated mobile test, asked to a Laravel project through its router.
use laravel_testing::mobile::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Asks a PHP server that starts for it, as the runner starts one for each test.
fn asked(project: &Path, data: Option<&Path>, path: &str, body: &Value) -> String {
    let (is_ok, answer) = answered(project, data, path, body);
    assert!(is_ok, "{answer}");
    answer
}

/// Whether it answered 200, and what it said.
fn answered(project: &Path, data: Option<&Path>, path: &str, body: &Value) -> (bool, String) {
    let router = Path::new(env!("CARGO_MANIFEST_DIR")).join("php/laravel-router.php");
    let mut command = Command::new("php");
    command
        .current_dir(project)
        .args(["-S", "127.0.0.1:0"])
        .arg(router)
        .env("APP_ENV", "testing")
        .env("LARAVEL_TEST_EFFECTS", project.join("effects.jsonl"))
        .env_remove("LARAVEL_TEST_DATA")
        .stderr(Stdio::piped());
    if let Some(data) = data {
        command.env("LARAVEL_TEST_DATA", data);
    }
    let mut server = command.spawn().unwrap();
    let mut lines = BufReader::new(server.stderr.take().unwrap()).lines();
    let host = lines
        .find_map(|line| {
            let line = line.unwrap();
            let (_, host) = line.split_once("(http://")?;
            Some(host.split_once(')')?.0.to_owned())
        })
        .expect("PHP stopped before startup");
    // It ends when PHP closes its side.
    let log = std::thread::spawn(move || lines.map_while(Result::ok).collect::<Vec<_>>());
    let body = body.to_string();
    let mut answer = String::new();
    let mut connection = std::net::TcpStream::connect(&host).unwrap();
    // In one piece: PHP's server can reject a request that arrives cut in its headers.
    let request = format!(
        "POST {path} HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    connection.write_all(request.as_bytes()).unwrap();
    connection.read_to_string(&mut answer).unwrap();
    server.kill().unwrap();
    server.wait().unwrap();
    // Shown when the test fails.
    println!("{}", log.join().unwrap().join("\n"));
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head.contains(" 200 OK"), body.to_owned())
}

#[test]
fn a_laravel_project_answers_with_its_own_object() {
    let project = tempfile::tempdir().unwrap();
    let project = project.path();
    let write = |path: &str, text: &str| {
        let path = project.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("php/vendor/autoload.php");
    let vendor = vendor.to_str().unwrap();
    write(
        "vendor/autoload.php",
        &format!("<?php return require '{vendor}';"),
    );
    write(
        "bootstrap/app.php",
        r#"<?php
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\Route;
return Application::configure(basePath: dirname(__DIR__))
    ->withRouting(using: static function () {
        Route::post('/orders', static fn () => 'an order of '.config('app.name'));
    })
    ->create();
"#,
    );
    write("bootstrap/cache/.gitignore", "*");
    write("storage/framework/views/.gitignore", "*");
    write("storage/logs/.gitignore", "*");
    write("config/app.php", "<?php return ['name' => 'Shop'];");
    // It asks the application, which must have started.
    let object = |from: &str| {
        format!(
            "<?php return new class {{
    public function shop(string $of): string {{ return config('app.name').\" {from} $of\"; }}
    public function open(string $place, ?string $note, int $seats = 4, string ...$more): array {{ return func_get_args(); }}
}};"
        )
    };
    write("tests/mobile-data.php", &object("of"));
    write("tests/other-data.php", &object("without"));
    let call = json!({"method": "shop", "args": ["chairs"]});
    let value = |answer: String| serde_json::from_str::<Value>(&answer).unwrap()["value"].take();
    let data = "/api/laravel-testing/data";
    assert_eq!(value(asked(project, None, data, &call)), "Shop of chairs");
    let other = project.join("tests/other-data.php");
    assert_eq!(
        value(asked(project, Some(&other), data, &call)),
        "Shop without chairs"
    );
    let open = |args: Value| {
        let call = json!({"method": "open", "args": args});
        answered(project, None, data, &call)
    };
    for (args, taken) in [
        (json!(["bar", null]), json!(["bar", null, 4])),
        (json!(["bar", "new", null]), json!(["bar", "new", 4])),
        (json!(["bar", "new", 2, "a"]), json!(["bar", "new", 2, "a"])),
    ] {
        let (is_ok, answer) = open(args);
        assert!(is_ok, "{answer}");
        assert_eq!(value(answer), taken);
    }
    // The default of a later argument doesn't take the place of the one that is missing.
    let (is_ok, answer) = open(json!(["bar"]));
    assert!(!is_ok && answer.contains("ArgumentCountError"), "{answer}");
    let order = asked(project, None, "/orders", &call);
    assert_eq!(order, "an order of Shop");
}
