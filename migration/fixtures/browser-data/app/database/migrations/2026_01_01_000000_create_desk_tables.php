<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::create('workspaces', function (Blueprint $table) {
            $table->uuid('id')->primary();
            $table->string('name');
            $table->string('plan');
            $table->text('api_token')->nullable();
            $table->dateTime('trial_ends_at')->nullable();
            $table->json('settings')->nullable();
            $table->timestamps();
        });
        Schema::create('projects', function (Blueprint $table) {
            $table->uuid('id')->primary();
            $table->foreignUuid('workspace_id')->constrained();
            $table->foreignId('owner_id')->constrained('users');
            $table->string('name');
            $table->string('reference');
            $table->string('status');
            $table->date('starts_on')->nullable();
            $table->timestamps();
            $table->softDeletes();
        });
        Schema::create('tasks', function (Blueprint $table) {
            $table->id();
            $table->foreignUuid('project_id')->constrained();
            $table->string('title');
            $table->boolean('done');
            $table->decimal('estimate', 8, 2)->nullable();
            $table->dateTime('due_at')->nullable();
            $table->timestamps();
        });
        Schema::create('tags', function (Blueprint $table) {
            $table->id();
            $table->string('name')->unique();
            $table->timestamps();
        });
        Schema::create('project_tag', function (Blueprint $table) {
            $table->foreignUuid('project_id')->constrained();
            $table->foreignId('tag_id')->constrained();
            $table->primary(['project_id', 'tag_id']);
        });
        Schema::create('invoices', function (Blueprint $table) {
            $table->id();
            $table->foreignUuid('project_id')->constrained();
            $table->string('number')->nullable();
            $table->integer('cents');
            $table->timestamps();
        });
    }
};
