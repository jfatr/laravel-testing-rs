//! Whether what listens to an event has a job in it, without writing all that the listener leads to.
use std::{path::Path, process::Command};

fn php(code: &str) -> String {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/reaches.php");
    let output = Command::new("php")
        .args(["-d", "auto_prepend_file=", "-d", "memory_limit=64M", "-r"])
        .arg(format!(
            "namespace Illuminate\\Contracts\\Container {{ interface Container {{}} }}\nnamespace {{ require $argv[1];\n{code}\n}}"
        ))
        .arg(runner)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_listener_has_the_job_that_its_pipeline_runs() {
    let found = php(r#"
        final class Pipeline
        {
            public function __construct(private array $jobs, private ?object $more = null) {}
            public function listener(): Closure { return function () { return $this->jobs; }; }
        }
        final class CreateDatabase {}
        $job = 'CreateDatabase';
        $own = [CreateDatabase::class];
        $loop = ['x']; $loop['again'] = &$loop;
        $asked = [
            (new Pipeline(['Other', CreateDatabase::class]))->listener(),
            (new Pipeline([new CreateDatabase]))->listener(),
            static function () use ($own) { return $own; },
            [CreateDatabase::class, 'handle'],
            CreateDatabase::class.'@handle',
            [CreateDatabase::class => true],
            (new Pipeline(['Other']))->listener(),
            static fn () => 1,
            $loop,
            null,
        ];
        echo implode('', array_map(static fn ($one) => reaches($one, $job) ? 'y' : 'n', $asked));
    "#);
    assert_eq!(found, "yyyyyynnnn");
}

#[test]
fn a_listener_that_leads_to_the_whole_application_costs_little() {
    // Each object has the next one twice: 2^60 ways lead to the last one, which leads to the first.
    let found = php(r#"
        final class Service { public ?object $one = null; public ?object $other = null; public mixed $value = null; }
        final class App implements Illuminate\Contracts\Container\Container { public array $made = ['CreateDatabase']; }
        $first = $last = new Service;
        for ($i = 0; $i < 60; $i++) { $next = new Service; $last->one = $last->other = $next; $last = $next; }
        $last->one = $first;
        $last->other = new App;
        $before = reaches($first, 'CreateDatabase');
        $last->value = ['CreateDatabase'];
        echo json_encode([$before, reaches($first, 'CreateDatabase')]);
    "#);
    assert_eq!(found, "[false,true]");
}
