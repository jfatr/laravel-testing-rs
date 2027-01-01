<?php

use App\Enums\Status;
use App\Models\Project;
use App\Models\Task;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\Route;

Route::get('/', fn () => view('projects', ['projects' => Project::with('workspace')->withCount('tasks')->orderBy('name')->get()]))->name('projects.index');

Route::get('/projects/{project}', fn (Project $project) => view('project', ['project' => $project->load(['workspace', 'owner', 'tags', 'tasks' => fn ($tasks) => $tasks->orderBy('id')])]))->name('projects.show');

Route::post('/projects/{project}/tasks', function (Request $request, Project $project) {
    $project->tasks()->create($request->validate(['title' => 'required|string']));

    return redirect()->route('projects.show', $project)->with('status', 'Task added');
})->name('tasks.store');

Route::post('/projects/{project}/rename', function (Request $request, Project $project) {
    $project->update($request->validate(['name' => 'required|string']) + ['status' => Status::Active]);

    return redirect()->route('projects.show', $project);
})->name('projects.rename');

Route::post('/projects/{project}/archive', function (Project $project) {
    $project->delete();

    return redirect()->route('projects.index');
})->name('projects.archive');

Route::post('/tasks/{task}/done', function (Task $task) {
    $task->update(['done' => true]);

    return redirect()->route('projects.show', $task->project_id);
})->name('tasks.done');

Route::get('/clock', fn () => view('clock', ['micros' => now()->format('u')]));
Route::get('/me', fn () => view('me'))->middleware('auth')->name('me');
Route::get('/login', fn () => view('login'))->name('login');
Route::post('/login', function (Request $request) {
    abort_unless(Auth::attempt($request->only('email', 'password')), 422);
    $request->session()->regenerate();

    return redirect()->route('me');
});

Route::post('/logout', function (Request $request) {
    Auth::logout();
    $request->session()->invalidate();

    return redirect()->route('login');
})->name('logout');
