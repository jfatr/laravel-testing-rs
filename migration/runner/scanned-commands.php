<?php
declare(strict_types=1);

// Laravel's console kernel requires this file in place of its scan of the command folders.
\PestRustUnit\BootScans::addCommands($this);
