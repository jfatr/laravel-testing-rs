<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('meters', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->timestamps();
        });
        Schema::create('probes', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('meter_id')->constrained();
            $table->timestamps();
        });
        Schema::create('readings', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('meter_id')->constrained();
            $table->foreignId('probe_id')->constrained();
            $table->foreignId('replaced_id')->nullable();
            $table->morphs('owner');
            $table->string('label');
            $table->string('kind');
            $table->integer('score')->nullable();
            $table->date('taken_on')->nullable();
            $table->softDeletes();
            $table->timestamps();
        });
    }
};
