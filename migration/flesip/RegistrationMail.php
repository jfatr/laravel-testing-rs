<?php
declare(strict_types=1);

use App\Enums\ExternalApi\MailManagement\Sendgrid\UserSendgridTemplateEnum;
use App\Services\ExternalApi\MailManagement\MailDispatcherService;
use Illuminate\Contracts\Container\Container;

// The two registration callbacks inspect only the template or the call count.
// Keep the original callback in the CLI and transfer only the enum value.
final class RegistrationMail
{
    private int $seen=0;
    private readonly string $file;
    private ?MailDispatcherService $mock=null;

    public function __construct(string $directory)
    {
        $this->file=$directory.'/registration-mail.jsonl';
    }

    public function publish(mixed $result): void
    {
        if (!$result instanceof MailDispatcherService || !$result instanceof Mockery\MockInterface || $this->mock) return;
        $this->mock=$result;
        if (!touch($this->file)) throw new RuntimeException('Cannot enable registration mail fixture');
    }

    public function attach(Container $app): void
    {
        if (!is_file($this->file)) return;
        $dispatcher=Mockery::mock(MailDispatcherService::class);
        $dispatcher->shouldReceive('mailDispatcherSend')->andReturnUsing(
            function ($to,UserSendgridTemplateEnum $template): void {
                $line=json_encode($template->value,JSON_THROW_ON_ERROR)."\n";
                if (file_put_contents($this->file,$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
                    throw new RuntimeException('Cannot record registration template');
                }
            });
        $app->instance(MailDispatcherService::class,$dispatcher);
    }

    public function refresh(): void
    {
        if (!$this->mock) return;
        $file=fopen($this->file,'rb');
        if (!$file) throw new RuntimeException('Missing registration fixture');
        try {
            if (!flock($file,LOCK_SH)) throw new RuntimeException('Cannot lock registration fixture');
            $lines=stream_get_contents($file,null,$this->seen);
            if ($lines===false) throw new RuntimeException('Cannot read registration fixture');
            $this->seen+=strlen($lines);
        } finally {
            fclose($file);
        }
        foreach (explode("\n",$lines) as $line) {
            if ($line==='') continue;
            $template=UserSendgridTemplateEnum::from(json_decode($line,true,flags:JSON_THROW_ON_ERROR));
            $this->mock->mailDispatcherSend([], $template, [], []);
        }
    }
}
