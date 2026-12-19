<?php
declare(strict_types=1);

require_once __DIR__.'/../source.php';

// Each case: the steps the compiler writes, and what the file keeps.
$cases = [
    'operands join their call, in order' => [
        'let value = php!(app, "$this")?;
let value_2 = php!(app, "$this->board")?;
let value_3 = php!(app, "Status::Ready")?;
php!(app, "($value->epic = makeEpic($value_2, $arg2))", value, value_2, arg2 = array!["status" => value_3, "name" => "it\'s"])?;',
        <<<'RUST'
        php!(app, r#"$this->epic = makeEpic($this->board, ['status' => Status::Ready, 'name' => 'it\'s'])"#)?;
        RUST ],
    'a value that is read again keeps its name' => [
        'let user = php!(app, "makeUser()")?;
php!(app, "login($user)", user)?;
php!(app, "logout($user)", user)?;',
        null ],
    'a call does not move behind another call' => [
        'let b = php!(app, "second()")?;
php!(app, "use(first(), $b)", b)?;',
        null ],
    'a call does not move behind a property that it could change' => [
        'let b = php!(app, "rename($x)", x)?;
php!(app, "pair($x->name, $b)", x, b)?;',
        null ],
    'an operand that PHP may skip stays outside' => [
        'let b = php!(app, "load()")?;
php!(app, "$a ?? $b", a, b)?;',
        null ],
    'a reference needs a variable' => [
        'php!(app, "sort($arg1)", arg1 = list![2, 1])?;',
        null ],
    'a box keeps its variable' => [
        'let box = php!(app, r#"(object)["value"=>$x]"#, x)?;
php!(app, "change($box->value)", box)?;',
        null ],
    'text joins text' => [
        'let id = php!(app, "$user->id", user)?;
let id = scalar!(app, "cast_string", "(string)$id", id)?;
let path = scalar!(app, "concat", "($arg1 . $id)", arg1 = "/users/", id)?;
let path = scalar!(app, "concat", "($path . $arg2)", path, arg2 = "/{x}")?;
let response = app.get(path).await;',
        'let uri = text!(app, "/users/{}/{{x}}", php!(app, "$user->id", user)?)?;
let response = app.get(uri).await;' ],
    'checks read as a sentence' => [
        'let json = php!(app, "$user->refresh()->name", user)?;
let actual_0 = json;
checks.record(1);
assert!(!actual_0.check("toBe", &text("Ana"))?, "toBe at PHP line 3");',
        'checks.expect(php!(app, "$user->refresh()->name", user)?).not().to_be("Ana")?;' ],
    'only a Rust response answers in Rust' => [
        'let response = php!(app, "other()")?;
let a = php!(app, "$response->json(\'id\')", response)?;
keep(&a, &response);
let response = app.get("/").await;
let b = php!(app, "$response->json(\'id\')", response)?;
keep(&b);',
        'let response = php!(app, "other()")?;
let a = php!(app, "$response->json(\'id\')", response)?;
keep(&a, &response);
let response = app.get("/").await;
let b = response.json_path("id");
keep(&b);' ],
];
foreach ($cases as $name=>[$code,$want]) {
    $wrap = static fn($body)=>"fn a() {\n$body\n}\n";
    $got = RustTidy::apply($wrap($code));
    if ($got!==$wrap($want ?? $code)) {
        fwrite(STDERR,"$name\n--- want\n".$wrap($want ?? $code)."--- got\n$got");
        exit(1);
    }
}
echo 'Verified ',count($cases)," joined steps\n";
