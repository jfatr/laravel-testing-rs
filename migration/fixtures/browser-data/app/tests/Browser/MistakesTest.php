<?php

// Each of these fails in Pest, and has to fail against both applications.

use App\Models\Project;
use App\Models\Tag;
use App\Models\Task;
use App\Models\User;
use App\Models\Workspace;

it('expects another text', function () {
    $project = Project::factory()->create(['name' => 'Rocket']);

    visit("/projects/{$project->id}")->assertSeeIn('#reference', 'PRJ-ROCKETS');
});

it('expects another value of a column', function () {
    $task = Task::factory()->create(['estimate' => '2.50']);

    expect($task->refresh()->estimate)->toBe('2.5');
});

it('expects a row that the page did not write', function () {
    $project = Project::factory()->create();
    visit("/projects/{$project->id}")->fill('title', 'Paint')->press('Add')->assertSee('Paint');

    $this->assertDatabaseHas('tasks', ['title' => 'Paint', 'done' => true]);
});

it('visits a deleted model', function () {
    $project = Project::factory()->create(['name' => 'Gone']);
    $project->delete();

    visit("/projects/{$project->id}")->assertSee('Gone');
});

it('refreshes a row that is gone', function () {
    $task = Task::factory()->create();
    Task::query()->delete();

    $task->refresh();
    visit('/')->assertSee('Projects');
});

it('expects the row of another case', function () {
    visit('/')->assertSee('Projects');

    expect(Workspace::query()->where('name', 'Acme')->exists())->toBeTrue();
});

it('names a relation that is not there', function () {
    Project::factory()->for(User::factory())->create();

    visit('/')->assertSeeIn('#total', '1 projects');
});

it('repeats a unique value', function () {
    Tag::factory()->create(['name' => 'urgent']);
    Tag::factory()->create(['name' => 'urgent']);

    visit('/')->assertSee('Projects');
});

it('counts a deleted row', function () {
    Project::factory()->count(2)->create()->first()->delete();

    visit('/')->assertSeeIn('#total', '2 projects');
});

it('reads a date in another timezone', function () {
    $task = Task::factory()->create(['due_at' => '2026-07-01 00:30:00']);

    visit("/projects/{$task->project_id}")->assertSeeIn("#task-{$task->id} .due", '30/06/2026 22:30');
});

it('goes on signed in as somebody else', function () {
    $this->actingAs(User::factory()->create(['name' => 'Ada']));

    visit('/me')->assertSee('Hello Grace');
});

it('takes an enum for its value', function () {
    $project = Project::factory()->create();
    visit('/')->assertSee('Projects');

    expect($project->status)->toBe('draft');
});

it('takes a date for its text', function () {
    $task = Task::factory()->create();
    visit('/')->assertSee('Projects');

    expect($task->due_at)->toBe('2026-01-15 18:45:00');
});

it('takes a collection for an array', function () {
    $task = Task::factory()->create(['title' => 'One']);
    visit('/')->assertSee('Projects');

    expect($task->project->tasks->pluck('title'))->toEqual(['One']);
});

it('misses one of a list in JSON that is there', function () {
    Workspace::factory()->create();
    visit('/')->assertSee('Projects');

    $this->assertDatabaseMissing('workspaces', ['settings->week[0]' => 1]);
});
