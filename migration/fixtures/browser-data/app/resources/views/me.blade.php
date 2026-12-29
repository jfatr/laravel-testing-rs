@extends('layout')
@section('body')
<h1>Hello {{ auth()->user()->name }}</h1>
<form method="post" action="/logout">@csrf<button>Leave</button></form>
@endsection
