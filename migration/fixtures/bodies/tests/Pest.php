<?php

use Tests\BrowserCase;

require_once __DIR__.'/bootstrap.php';

pest()->extend(BrowserCase::class)->in('Browser');
