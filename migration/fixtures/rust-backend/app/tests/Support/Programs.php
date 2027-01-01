<?php

namespace Tests\Support;

use Symfony\Component\Process\Process;

/** The programs that the tests run, as a harness of a script does. */
final class Programs
{
    /** @return array<string, mixed> what a program says of a run with an input and a variable of its own */
    public static function echoes(string $input): array
    {
        $process = new Process(['/bin/sh', '-c', 'cat; printf %s "$ONE" >&2; exit 3'], sys_get_temp_dir(), ['ONE' => 'more']);
        $process->setInput($input);
        $process->setTimeout(20);
        $before = $process->getExitCode();

        return ['before' => $before, 'ran' => $process->run(), 'output' => $process->getOutput(), 'error' => $process->getErrorOutput(), 'good' => $process->isSuccessful(), 'code' => $process->getExitCode()];
    }

    public static function line(string ...$words): string
    {
        return (new Process($words))->getCommandLine();
    }

    public static function output(array $command, ?string $folder = null, ?float $timeout = 60): string
    {
        return (new Process($command, $folder, null, null, $timeout))->mustRun()->getOutput();
    }

    public static function code(string $program): int
    {
        return (new Process([$program]))->run();
    }

    public static function shell(string $line, array $variables): string
    {
        return Process::fromShellCommandline($line, null, $variables)->mustRun()->getOutput();
    }

    /** What env() answers while the variable has this value. */
    public static function variable(string $name, string $value): mixed
    {
        putenv($name.'='.$value);
        $read = env($name, 'other');
        putenv($name);

        return $read;
    }

    /** @return array{int, bool} the bytes it wrote for who looks at the run, and whether it can */
    public static function complains(string $line): array
    {
        return [fwrite(STDERR, $line), is_resource(STDERR)];
    }

    /** The permissions of a file that gets these. */
    public static function mode(int $mode): string
    {
        $file = tempnam(sys_get_temp_dir(), 'mode');
        chmod($file, $mode);
        $read = sprintf('%o', fileperms($file));
        unlink($file);

        return $read;
    }

    /** The first digit of its permissions: 4 is a folder. */
    public static function kind(string $path): string
    {
        return substr(sprintf('%o', fileperms($path)), 0, 1);
    }

    /** @return list<string> this folder and this file, and the lines of a file beside them */
    public static function places(): array
    {
        return [__DIR__, __FILE__, dirname(__DIR__, 2), file(__DIR__.'/../Pest.php', FILE_IGNORE_NEW_LINES)[0]];
    }
}
