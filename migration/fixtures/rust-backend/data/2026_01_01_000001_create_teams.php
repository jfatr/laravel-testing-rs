<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('teams', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->string('slug')->unique();
            $table->decimal('price', 8, 2)->nullable();
            $table->json('meta')->nullable();
            $table->timestamps();
        });
        Schema::table('users', fn (Blueprint $table) => $table->foreignId('team_id')->nullable()->constrained());
    }
};
