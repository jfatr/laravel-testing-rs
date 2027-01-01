<?php

// The data steps by how often browser suites use them, and some that only PHP can answer.

use App\Enums\Plan;
use App\Enums\Status;
use App\Models\Project;
use App\Models\Tag;
use App\Models\Task;
use App\Models\User;
use App\Models\Workspace;
use Illuminate\Support\Facades\DB;

it('makes a sequence for a parent', function () {
    $project = Project::factory()->create();
    Task::factory()->count(3)->sequence(['title' => 'One'], ['title' => 'Two'], ['title' => 'Three', 'done' => true])->for($project)->create();

    visit("/projects/{$project->id}")->assertSee('One')->assertSee('Two')->assertSee('Three');

    expect($project->tasks()->where('done', true)->count())->toBe(1)
        ->and($project->tasks->pluck('title')->all())->toBe(['One', 'Two', 'Three']);
});

it('nests the parents', function () {
    $task = Task::factory()->for(Project::factory()->active()->for(Workspace::factory()->pro()->state(['name' => 'Nested'])))->create();

    visit("/projects/{$task->project_id}")
        ->assertSeeIn('#status', $task->project->status->value)
        ->assertSeeIn('#workspace', 'Nested ('.Plan::Pro->value.')');

    expect($task->project->workspace->trial_ends_at)->toBeNull();
});

it('names the relations in the method', function () {
    $project = Project::factory()->hasTasks(2, ['done' => true])->forWorkspace(['name' => 'Magic'])->create();

    visit("/projects/{$project->id}")->assertSeeIn('#workspace', 'Magic')->assertSeeIn("#task-{$project->tasks()->first()->id} .state", 'done');

    $this->assertDatabaseCount('tasks', 2);
});

it('attaches many', function () {
    $project = Project::factory()->hasAttached(Tag::factory()->count(2)->sequence(['name' => 'blue'], ['name' => 'red']))->create();

    visit("/projects/{$project->id}")->assertSeeIn('#tags', 'blue, red');

    $project->tags()->detach();
    expect($project->tags()->exists())->toBeFalse();
});

it('reads an array, a date and an enum', function () {
    $workspace = Workspace::factory()->create(['settings' => ['locale' => 'fr'], 'trial_ends_at' => '2026-12-31 23:30:00']);
    $project = Project::factory()->for($workspace)->create(['starts_on' => '2026-10-18', 'status' => Status::Active]);

    visit("/projects/{$project->id}")
        ->assertSeeIn('#locale', $workspace->settings['locale'])
        ->assertSeeIn('#trial', $workspace->trial_ends_at->format('d/m/Y H:i'))
        ->assertSeeIn('#starts', $project->starts_on->addDays(7)->subDays(7)->format('d/m/Y'))
        ->assertSeeIn('#status', $project->status->value);

    expect($project->status)->toBe(Status::Active)
        ->and($project->starts_on)->toEqual('2026-10-18 00:00:00')
        ->and($workspace->settings)->toBe(['locale' => 'fr'])
        ->and($workspace->projects)->toHaveCount(1);
});

it('travels in time', function () {
    $this->travelTo('2027-02-03 00:15:00');
    $project = Project::factory()->create();

    visit("/projects/{$project->id}")->assertSeeIn('#created', '03/02/2027')->fill('title', 'Later')->press('Add')->assertSee('Later');

    expect(Task::firstWhere('title', 'Later')->created_at->format('Y-m-d'))->toBe('2027-02-03');
});

it('travels to a part of a second', function () {
    $this->travelTo('2027-02-03 00:15:00.654321');

    visit('/clock')->assertSeeIn('#micros', '654321');
});

it('asks for one of a list in JSON', function () {
    Workspace::factory()->create();

    visit('/')->assertSee('Projects');

    $this->assertDatabaseHas('workspaces', ['settings->week[0]' => 1]);
    $this->assertDatabaseMissing('workspaces', ['settings->week[0]' => 5]);
});

// What the two leave is compared with Pest's.
it('leaves the dates that it wrote by hand', function () {
    $project = Project::factory()->create();
    DB::table('tasks')->insert(['project_id' => $project->id, 'title' => 'By hand', 'done' => false, 'created_at' => '2026-01-02T03:04:05.987']);
    Task::factory()->create(['title' => 'By its factory']);

    visit('/login')->assertPathIs('/login');

    expect(Task::count())->toBe(2);
});

it('sums as the database does', function () {
    Task::factory()->count(2)->create();

    visit('/login')->assertPathIs('/login');

    expect(is_float(Task::sum('estimate')))->toBe(DB::getDriverName() === 'sqlite')
        ->and((float) Task::sum('estimate'))->toBe(3.0);
});

it('asks for the rows of relations', function () {
    $project = Project::factory()->has(Task::factory()->count(2)->sequence(['title' => 'One'], ['title' => 'Two']))->create(['name' => 'Rocket']);
    $project->tags()->attach(Tag::factory()->create(['name' => 'urgent']));
    Project::factory()->has(Task::factory()->state(['title' => 'One']))->create(['name' => 'Boat']);

    visit('/login')->assertPathIs('/login');

    expect(Project::has('tasks', '>=', 2)->pluck('name')->all())->toBe(['Rocket'])
        ->and(Project::whereHas('tags', fn ($query) => $query->where('name', 'urgent'))->pluck('name')->all())->toBe(['Rocket'])
        ->and(Project::doesntHave('tags')->pluck('name')->all())->toBe(['Boat'])
        ->and(Task::whereHas('project.tags')->count())->toBe(2)
        ->and(Task::distinct()->count('title'))->toBe(2)
        ->and(Task::distinct()->orderBy('title')->pluck('title')->all())->toBe(['One', 'Two'])
        ->and(Task::distinct()->pluck('due_at'))->toHaveCount(1);
});

it('changes many rows with a query', function () {
    $project = Project::factory()->has(Task::factory()->count(2))->create();
    Task::where('project_id', $project->id)->update(['title' => 'Same']);
    $task = Task::query()->latest('id')->first();
    $task->done = true;
    $task->save();

    visit("/projects/{$project->id}")->assertSeeIn("#task-{$task->id} .title", 'Same')->assertSeeIn("#task-{$task->id} .state", 'done');
});

it('deletes and restores', function () {
    $project = Project::factory()->create(['name' => 'Twice']);
    $project->delete();
    visit('/')->assertDontSee('Twice');

    $project->restore();
    visit('/')->assertSee('Twice');

    $task = Task::factory()->for($project)->create();
    $task->delete();
    $this->assertDatabaseMissing('tasks', ['id' => $task->id]);
    $this->assertModelMissing($task);
});

it('leaves', function () {
    $this->actingAs(User::factory()->create(['name' => 'Ada']));

    visit('/me')->assertSee('Hello Ada')->press('Leave')->assertPathIs('/login')->navigate('/me')->assertPathIs('/login');
});

it('enters again after it left', function () {
    $grace = User::factory()->create(['name' => 'Grace']);
    $this->actingAs(User::factory()->create(['name' => 'Ada']));
    $page = visit('/me')->assertSee('Hello Ada')->press('Leave')->assertPathIs('/login');

    $this->actingAs($grace);

    $page->navigate('/me')->assertSee('Hello Grace');
});

it('enters as somebody else', function () {
    User::factory()->create(['name' => 'Grace', 'email' => 'grace@example.com']);
    $this->actingAs(User::factory()->create(['name' => 'Ada']));

    visit('/login')->fill('email', 'grace@example.com')->fill('password', 'password')->press('Enter')->assertSee('Hello Grace');
});

it('sets the configuration', function () {
    config(['app.name' => 'Other']);

    visit('/')->assertSee('Projects');
});

it('reads a date in UTC', function () {
    $workspace = Workspace::factory()->create();

    visit('/')->assertSee('Projects');

    expect($workspace->trial_ends_at->utc()->format('Y-m-d H:i'))->toBe('2026-07-15 07:30');
});

it('makes a state with a function', function () {
    $project = Project::factory()->state(fn (array $attributes) => ['name' => strtoupper($attributes['name'])])->create();

    visit('/')->assertSee($project->name);
});

it('fakes the mail', function () {
    Illuminate\Support\Facades\Mail::fake();

    visit('/')->assertSee('Projects');

    Illuminate\Support\Facades\Mail::assertNothingSent();
});

it('waits for its page', function () {
    visit('/')->assertSee('Projects');
})->skip('its page is not written');

it('skips itself', function () {
    if (Project::count() === 0) {
        $this->markTestSkipped('there is no project');
    }

    visit('/')->assertSee('Projects');
});
