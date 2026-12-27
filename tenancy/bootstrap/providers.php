<?php
return getenv('LAB_R8') && getenv('OCTANE_LAB') === '1' ? [
    TestingBridge\WorkerSetup::class,
    TestingBridge\SeedFixture::class,
] : [];
