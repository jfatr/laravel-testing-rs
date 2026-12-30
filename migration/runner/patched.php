<?php
declare(strict_types=1);

namespace PestRustUnit;

// Gives one file to `require`, and leaves files as they were as soon as PHP opens it.
final class PatchedSource
{
    private static ?string $code = null;
    public $context;
    private string $text = '';
    private int $at = 0;
    private array $stat = [];

    /** `require_once` of a file with other code: its path is the same, for errors, reflection and __DIR__. */
    public static function load(string $path, string $code): void
    {
        self::$code = $code;
        stream_wrapper_unregister('file');
        stream_wrapper_register('file',self::class);
        try {
            (static function (string $path): void { require_once $path; })($path);
        } finally {
            if (self::$code!==null) self::restore();
        }
    }

    private static function restore(): void
    {
        self::$code = null;
        stream_wrapper_restore('file');
    }

    public function stream_open(string $path, string $mode, int $options, ?string &$opened): bool
    {
        $this->text = (string)self::$code;
        self::restore();
        $this->stat = ['size'=>strlen($this->text)]+(stat($path) ?: []);
        return true;
    }

    public function stream_read(int $count): string
    {
        $part = substr($this->text,$this->at,$count);
        $this->at += strlen($part);
        return $part;
    }

    public function stream_eof(): bool
    {
        return $this->at>=strlen($this->text);
    }

    public function stream_stat(): array
    {
        return $this->stat;
    }

    public function url_stat(string $path, int $flags): array|false
    {
        $code = self::$code;
        self::restore();
        $stat = @stat($path);
        self::$code = $code;
        stream_wrapper_unregister('file');
        stream_wrapper_register('file',self::class);
        return $stat;
    }

    public function stream_set_option(int $option, int $first, ?int $second): bool
    {
        return false;
    }

    public function stream_close(): void {}
}
