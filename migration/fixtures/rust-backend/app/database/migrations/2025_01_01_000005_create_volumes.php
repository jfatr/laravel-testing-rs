<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('series', function (Blueprint $table): void {
            $table->id();
            $table->string('name')->unique();
            $table->integer('next')->default(1);
            $table->timestamps();
        });
        Schema::create('volumes', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->string('series')->nullable();
            $table->integer('number')->nullable();
            $table->string('code')->nullable();
            $table->string('state')->nullable();
            $table->decimal('price', 10, 2)->nullable();
            $table->json('label')->nullable();
            $table->string('log')->default('');
            $table->timestamps();
        });
    }
};
