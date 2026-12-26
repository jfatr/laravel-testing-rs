<?php

// Programs that were translated wrong once. `migration/verify-fuzz.sh` compares them with Pest before the
// random ones. Some of them have to fail, at the same place.

use App\Fz\{Box, Crate, Point};

describe('what was always right', function () {
    test('a loop with jumps', function () { $l = []; foreach ([1, 2, 3, 4] as $k => $v) { if ($v === 2) continue; if ($v === 4) break; $l[] = "$k:$v"; } expect($l)->toBe(['0:1', '2:3']); });
    test('a check that has to fail', function () {
        $n = 1;
        $f = function () use (&$n) { return ++$n; };
        $f();
        expect($n)->toBe(1);
    });
});
