@extends('layout')
@section('body')
<h1>Projects</h1>
@foreach ($projects as $project)
<p data-test="project-{{ $project->id }}"><a href="/projects/{{ $project->id }}">{{ $project->name }}</a> <span class="workspace">{{ $project->workspace->name }}</span> <span class="count">{{ $project->tasks_count }} tasks</span></p>
@endforeach
<p id="total">{{ $projects->count() }} projects</p>
@endsection
