<?php

namespace Database\Factories;

use App\Models\Member;
use Illuminate\Database\Eloquent\Factories\Factory;

class MemberFactory extends Factory
{
    private const array TITLES = ['Ms', 'Mx'];

    protected $model = Member::class;

    public function configure(): static
    {
        return $this->state(['remember_token' => 'team']);
    }

    public function definition(): array
    {
        return ['name' => 'Ada', 'email' => fake()->unique()->safeEmail(), 'password' => 'secret-'.self::TITLES[array_rand(self::TITLES)]];
    }

    /** @return array<string, string> the columns of somebody, for a row or for a request */
    public static function somebody(string $name, string $title = 'Mx', ?string $of = null): array
    {
        return ['name' => self::titled($name, $title), 'email' => strtolower($name).'@'.($of ?? 'example').'.com'];
    }

    private static function titled(string $name, string $title): string
    {
        return in_array($title, self::TITLES, true) ? "{$title} {$name}" : $name;
    }
}
