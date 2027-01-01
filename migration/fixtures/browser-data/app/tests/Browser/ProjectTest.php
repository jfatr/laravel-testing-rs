<?php

use App\Enums\Plan;
use App\Enums\Status;
use App\Models\Project;
use App\Models\Tag;
use App\Models\Task;
use App\Models\User;
use App\Models\Workspace;

it('lists what the factories made', function () {
    $workspace = Workspace::factory()->pro()->create(['name' => 'Acme']);
    Project::factory()->active()->for($workspace)->has(Task::factory()->count(3))->create(['name' => 'Rocket']);
    Project::factory()->count(2)->create();

    visit('/')
        ->assertSee('Rocket')
        ->assertSee('Acme')
        ->assertSee('3 tasks')
        ->assertSeeIn('#total', '3 projects');
});

it('shows a project with its relations', function () {
    $project = Project::factory()->named('Harbour')->create();
    $project->tags()->attach(Tag::factory()->create(['name' => 'urgent']));
    $task = Task::factory()->for($project)->create(['title' => 'Buy rope']);

    visit("/projects/{$project->id}")
        ->assertSeeIn('#reference', 'PRJ-HARBOUR')
        ->assertSeeIn('#status', Status::Draft->value)
        ->assertSeeIn('#workspace', $project->workspace->name)
        ->assertSeeIn('#workspace', Plan::Free->value)
        ->assertSeeIn('#token', $project->workspace->api_token)
        ->assertSeeIn('#owner', $project->owner->name)
        ->assertSeeIn('#starts', $project->starts_on->format('d/m/Y'))
        ->assertSeeIn('#trial', '15/07/2026 09:30')
        ->assertSeeIn('#tags', 'urgent')
        ->assertSeeIn("#task-{$task->id} .due", $task->due_at->format('d/m/Y H:i'))
        ->assertSeeIn("#task-{$task->id} .estimate", $task->estimate);
});

it('saves what the page sends', function () {
    $project = Project::factory()->create(['name' => 'Tower']);

    visit(route('projects.show', $project))
        ->fill('title', 'Lay bricks')
        ->press('Add')
        ->assertSeeIn('#flash', 'Task added')
        ->assertSee('Lay bricks');

    $this->assertDatabaseHas('tasks', ['title' => 'Lay bricks', 'project_id' => $project->id, 'done' => false]);
    $this->assertDatabaseCount('tasks', 1);
    expect($project->tasks()->count())->toBe(1);
});

it('finishes a task', function () {
    $task = Task::factory()->create();

    visit("/projects/{$task->project_id}")
        ->click("@done-{$task->id}")
        ->assertSeeIn("#task-{$task->id} .state", 'done');

    expect($task->refresh()->done)->toBeTrue();
});

it('sees a change made after the visit', function () {
    $project = Project::factory()->create(['name' => 'Before']);
    $page = visit("/projects/{$project->id}")->assertSee('Before');

    $project->update(['name' => 'Después']);

    $page->refresh()->assertSee('Después')->assertSeeIn('#reference', 'PRJ-DESPUéS');
    expect($project->fresh()->reference)->toBe('PRJ-DESPUéS');
});

it('renames with the effects of the observer', function () {
    $project = Project::factory()->create(['name' => 'Old']);

    visit("/projects/{$project->id}")
        ->fill('name', 'New')
        ->press('Rename')
        ->assertSeeIn('#status', 'active')
        ->assertSeeIn('#reference', 'PRJ-NEW');

    $project->refresh();
    expect($project->status)->toBe(Status::Active)
        ->and($project->reference)->toBe('PRJ-NEW');
});

it('archives with a soft delete', function () {
    $project = Project::factory()->create(['name' => 'Gone']);

    visit("/projects/{$project->id}")->press('Archive')->assertPathIs('/')->assertSeeIn('#total', '0 projects');

    $this->assertSoftDeleted($project);
    expect(Project::withTrashed()->count())->toBe(1)
        ->and(Project::count())->toBe(0);
});

it('signs a user in', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    $this->actingAs($user);

    visit('/me')->assertSee('Hello Ada');
});

it('starts without the rows of another case', function () {
    expect(Project::withTrashed()->count())->toBe(0)
        ->and(User::count())->toBe(0);

    visit('/')->assertSeeIn('#total', '0 projects');
});

it('numbers an invoice with a service', function () {
    $invoice = App\Models\Invoice::factory()->create();

    expect($invoice->refresh()->number)->toBe('INV-0001');
    visit("/projects/{$invoice->project_id}")->assertSeeIn('#status', 'draft');
});
