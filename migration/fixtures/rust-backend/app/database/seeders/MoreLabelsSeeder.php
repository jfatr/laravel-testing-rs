<?php

namespace Database\Seeders;

use App\Models\Label;
use Illuminate\Database\Seeder;

class MoreLabelsSeeder extends Seeder
{
    public function run(): void
    {
        Label::create(['name' => 'second', 'level' => 4]);
    }
}
