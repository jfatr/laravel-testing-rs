<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('shelves', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('parent_id')->nullable();
            $table->string('name');
            $table->unsignedInteger('position');
            $table->softDeletes();
        });
        Schema::create('shelves_closure', function (Blueprint $table): void {
            $table->id('closure_id');
            $table->foreignId('ancestor');
            $table->foreignId('descendant');
            $table->unsignedInteger('depth');
        });
    }
};
