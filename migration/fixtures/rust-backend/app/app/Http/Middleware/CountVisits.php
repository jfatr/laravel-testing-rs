<?php

namespace App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Symfony\Component\HttpFoundation\Response;

class CountVisits
{
    public function handle(Request $request, Closure $next): Response
    {
        Cache::increment('visits');

        return $next($request);
    }
}
