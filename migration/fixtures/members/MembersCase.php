<?php
// A test case whose members aren't public, and the traits of `uses()`, whose private ones a test reaches too.
namespace App {
    final class Member
    {
        public ?string $nickname=null;
        public function __construct(public string $name, protected int $pin=7) {}
    }
}

namespace {
use App\Member;

abstract class MembersCase extends PHPUnit\Framework\TestCase
{
    protected Member $member;
    protected ?Member $guest=null;
    protected int $visits=0;
    protected array $roles=['editor'];
    protected readonly string $token;
    private string $secret='of the parent';

    protected function setUp(): void
    {
        parent::setUp();
        $this->member=new Member('Ada');
        $this->token='t-1';
    }

    protected function actingAs(Member $member, string ...$roles): static
    {
        $this->visits++;
        $this->roles=[...$this->roles,...$roles];
        $member->nickname="{$member->name} the ".end($this->roles);
        return $this;
    }

    protected function greeting(string $sign='!'): string { return "Hello {$this->member->nickname}$sign"; }
    private function whisper(): string { return 'of the parent'; }

    // For the bootstrap, which begins the case as PHPUnit would.
    public function scenario(): void {}
    public function begin(): static { $this->setUp(); return $this; }
}

trait MembersNotes
{
    private array $notes=[];

    private function jot(string $text): int
    {
        $this->notes[]=$text;
        return count($this->notes);
    }
}
}
