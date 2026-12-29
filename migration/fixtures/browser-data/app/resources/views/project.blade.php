@extends('layout')
@section('body')
<h1>{{ $project->name }}</h1>
<p id="reference">{{ $project->reference }}</p>
<p id="status">{{ $project->status->value }}</p>
<p id="workspace">{{ $project->workspace->name }} ({{ $project->workspace->plan->value }})</p>
<p id="token">{{ $project->workspace->api_token }}</p>
<p id="locale">{{ $project->workspace->settings['locale'] ?? '' }}</p>
<p id="owner">{{ $project->owner->name }}</p>
<p id="starts">{{ $project->starts_on?->format('d/m/Y') }}</p>
<p id="trial">{{ $project->workspace->trial_ends_at?->format('d/m/Y H:i') }}</p>
<p id="created">{{ $project->created_at->format('d/m/Y') }}</p>
<p id="tags">{{ $project->tags->pluck('name')->sort()->implode(', ') }}</p>
@if (session('status'))<p id="flash">{{ session('status') }}</p>@endif
<ul>
@foreach ($project->tasks as $task)
<li id="task-{{ $task->id }}"><span class="title">{{ $task->title }}</span> <span class="due">{{ $task->due_at?->format('d/m/Y H:i') }}</span> <span class="estimate">{{ $task->estimate }}</span> <span class="state">{{ $task->done ? 'done' : 'open' }}</span>
<form method="post" action="/tasks/{{ $task->id }}/done">@csrf<button data-test="done-{{ $task->id }}">Finish</button></form></li>
@endforeach
</ul>
<form method="post" action="/projects/{{ $project->id }}/tasks">@csrf<input name="title"><button>Add</button></form>
<form method="post" action="/projects/{{ $project->id }}/rename">@csrf<input name="name"><button>Rename</button></form>
<form method="post" action="/projects/{{ $project->id }}/archive">@csrf<button>Archive</button></form>
@endsection
