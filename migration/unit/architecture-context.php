<?php
declare(strict_types=1);

// Optional, isolated bootstrap for explicitly indexed architecture helpers.
// Load before Composer in the unit worker only. No test registration.
namespace PestRustUnit {
    final class ArchitectureChecks
    {
        private static ?\Closure $sink = null;
        private static int $observed = 0;

        public static function run(string $symbol, string $hash, int $count, \Closure $sink, \Closure $invoke): void
        {
            if (self::$sink !== null) throw new \LogicException('Nested architecture check');
            [$class,$method] = explode('::',$symbol,2);
            $path = (new \ReflectionMethod($class,$method))->getFileName();
            if (!$path || hash_file('sha256',$path)!==$hash) throw new Stopped('Architecture helper changed');
            self::$observed = 0;
            self::$sink = $sink;
            try {
                $invoke();
                if (self::$observed!==$count) throw new Stopped('Unexpected architecture assertion count');
            } finally {
                self::$sink = null;
                self::$observed = 0;
            }
        }

        public function __construct(private array $rows)
        {
            if (self::$sink===null) throw new \LogicException('No active architecture check');
        }

        public function toBeEmpty(string $message = ''): void
        {
            if (self::$sink===null) throw new \LogicException('No active architecture check');
            (self::$sink)($this->rows,$message);
            ++self::$observed;
        }
    }
}

namespace {
    if (function_exists('expect')) {
        throw new LogicException('Load the architecture context without Pest');
    } else {
        function expect(array $rows): \PestRustUnit\ArchitectureChecks
        {
            if (func_num_args()!==1) throw new LogicException('Expected one architecture subject');
            return new \PestRustUnit\ArchitectureChecks($rows);
        }
    }
}
