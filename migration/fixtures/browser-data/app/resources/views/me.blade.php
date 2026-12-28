@extends('layout')
@section('body')
<h1>Hello {{ auth()->user()->name }}</h1>
@endsection
