@extends('layout')
@section('body')
<form method="post" action="/login">@csrf<input name="email"><input name="password" type="password"><button>Enter</button></form>
@endsection
