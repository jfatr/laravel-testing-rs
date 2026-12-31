<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('owners', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->string('status')->nullable();
            $table->integer('score')->default(0);
            $table->json('notes')->nullable();
            $table->string('log')->default('');
            $table->timestamps();
        });
        Schema::create('items', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('owner_id')->nullable();
            $table->string('name');
            $table->string('status')->nullable();
            $table->integer('score')->default(0);
            $table->json('notes')->nullable();
            $table->date('made_on')->nullable();
            $table->timestampTz('sold_at')->nullable();
            $table->string('log')->default('');
            $table->softDeletes();
            $table->timestamps();
        });
        Schema::create('letters', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('owner_id')->nullable();
            $table->json('title')->nullable();
            $table->nullableMorphs('about');
        });
    }
};
