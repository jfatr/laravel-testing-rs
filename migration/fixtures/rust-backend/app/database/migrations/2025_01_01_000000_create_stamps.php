<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('stamps', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->string('plan')->default('free');
            $table->string('color')->default('blue');
            $table->timestamps();
        });
    }
};
