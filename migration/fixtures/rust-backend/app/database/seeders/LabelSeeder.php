<?php

namespace Database\Seeders;

use App\Models\Label;
use Illuminate\Database\Seeder;

class LabelSeeder extends Seeder
{
    public function run(): void
    {
        Label::create(['name' => 'first', 'level' => 3]);
        $this->call(MoreLabelsSeeder::class);
    }
}
