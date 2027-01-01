<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('sources', function (Blueprint $table): void {
            $table->string('id')->primary();
            $table->string('name');
            $table->timestamps();
        });
        // Whose key is a number or a text: the column has both as a text.
        Schema::create('clippings', function (Blueprint $table): void {
            $table->id();
            $table->string('text');
            $table->string('about_type')->nullable();
            $table->string('about_id')->nullable();
            $table->timestamps();
        });
    }
};
