<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        // Two columns of deletions: the model says which one is its own.
        Schema::create('drafts', function (Blueprint $table): void {
            $table->id();
            $table->string('name');
            $table->bigInteger('size')->default(0);
            $table->integer('pages')->default(0);
            $table->boolean('is_open')->default(false);
            $table->timestamp('archived_at')->nullable();
            $table->softDeletes();
            $table->timestamps();
        });
        Schema::create('labels', function (Blueprint $table): void {
            $table->id();
            $table->string('name')->unique();
            $table->string('slug')->default('');
            $table->integer('level')->default(0);
            $table->timestamps();
        });
        Schema::create('draft_label', function (Blueprint $table): void {
            $table->foreignId('draft_id')->constrained();
            $table->foreignId('label_id')->constrained();
            $table->integer('level')->default(0);
            $table->timestamps();
        });
        Schema::create('remarks', function (Blueprint $table): void {
            $table->id();
            $table->foreignId('draft_id')->nullable()->constrained();
            $table->string('text')->nullable();
            $table->nullableMorphs('about');
        });
    }
};
